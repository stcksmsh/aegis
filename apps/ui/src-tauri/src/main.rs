#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod sheet_print;
// The Store build: the Store updates Aegis, and start at login is the package's startup task.
#[cfg(all(feature = "store", windows))]
mod startup_task;
#[cfg(not(feature = "store"))]
mod updater;

use aegis_agent::i18n::{t, tr};
use std::collections::HashSet;
use std::path::PathBuf;
use tauri::image::Image;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Emitter, Manager, WindowEvent};
#[cfg(not(all(feature = "store", windows)))]
use tauri_plugin_autostart::{MacosLauncher, ManagerExt};
use tauri_plugin_dialog::DialogExt;
use tokio::sync::oneshot;

fn expand_path(path: &str) -> PathBuf {
    let path = path.trim();
    if path.starts_with("~/") {
        // USERPROFILE is the Windows equivalent of HOME.
        if let Some(home) = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")) {
            return PathBuf::from(home).join(path.trim_start_matches("~/"));
        }
    }
    PathBuf::from(path)
}

#[tauri::command]
fn open_path(path: String) -> Result<(), String> {
    open_in_file_manager(&expand_path(&path))
}

#[tauri::command]
fn open_logs() -> Result<(), String> {
    let dir = aegis_agent::log_dir().ok_or("Log folder not available")?;
    open_in_file_manager(&dir)
}

fn open_in_file_manager(path: &std::path::Path) -> Result<(), String> {
    if !path.exists() {
        return Err(format!("Path does not exist: {}", path.display()));
    }
    #[cfg(target_os = "linux")]
    let program = "xdg-open";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(windows)]
    let program = "explorer";
    std::process::Command::new(program)
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

/// A backup on the plugged-in drive, as the tray lists it.
#[derive(serde::Deserialize)]
struct TrayBackup {
    id: String,
    label: String,
    running: bool,
}

/// The tray's status line (updated in place), what the menu was last built from, the icon's
/// state, and the problems the window was already opened for.
#[derive(Default)]
struct Tray {
    status: Option<MenuItem<tauri::Wry>>,
    menu_key: String,
    icon: String,
    seen: HashSet<String>,
}

struct TrayState(std::sync::Mutex<Tray>);

/// The tray icon for a state from the frontend ("running", "problem", "overdue"; else idle).
/// macOS gets the black template glyphs: the badge's shape tells the states apart there.
fn tray_icon(state: &str) -> &'static [u8] {
    #[cfg(target_os = "macos")]
    return match state {
        "running" => include_bytes!("../icons/tray/template-running.png"),
        "problem" => include_bytes!("../icons/tray/template-problem.png"),
        "overdue" => include_bytes!("../icons/tray/template-overdue.png"),
        _ => include_bytes!("../icons/tray/template.png"),
    };
    #[cfg(not(target_os = "macos"))]
    match state {
        "running" => include_bytes!("../icons/tray/color-running.png"),
        "problem" => include_bytes!("../icons/tray/color-problem.png"),
        "overdue" => include_bytes!("../icons/tray/color-overdue.png"),
        _ => include_bytes!("../icons/tray/color.png"),
    }
}

/// Remembers `problems` and says whether any of them is new, so the window opens once per
/// problem and not on every poll.
fn first_seen(seen: &mut HashSet<String>, problems: &[String]) -> bool {
    // Not `any`: every problem must be recorded, even after the first new one.
    problems
        .iter()
        .filter(|p| seen.insert((*p).clone()))
        .count()
        > 0
}

/// Called by the frontend whenever it polls agent status. `drive`: the plugged-in drive's name.
/// `state` picks the icon; `attention` lists the problems only the user can solve, and a new one
/// opens the window unless it is already showing. The menu is rebuilt only when the drive or its
/// backups change, so an open menu isn't closed by every refresh.
#[tauri::command]
fn set_tray_status(
    app: AppHandle,
    text: String,
    state: String,
    attention: Vec<String>,
    backups: Vec<TrayBackup>,
    drive: Option<String>,
) {
    if let Some(tray) = app.tray_by_id("main") {
        let _ = tray.set_tooltip(Some(format!("Aegis — {}", text)));
    }
    let Some(tray_state) = app.try_state::<TrayState>() else {
        return;
    };
    let mut current = tray_state.0.lock().unwrap_or_else(|e| e.into_inner());
    if current.icon != state {
        if let (Some(tray), Ok(icon)) =
            (app.tray_by_id("main"), Image::from_bytes(tray_icon(&state)))
        {
            let swapped = tray.set_icon(Some(icon));
            #[cfg(target_os = "macos")]
            let swapped = swapped.and_then(|()| tray.set_icon_as_template(true));
            // A failed swap is tried again at the next poll.
            if swapped.is_ok() {
                current.icon = state;
            }
        }
    }
    if first_seen(&mut current.seen, &attention) {
        if let Some(window) = app.get_webview_window("main") {
            let visible =
                window.is_visible().unwrap_or(false) && !window.is_minimized().unwrap_or(false);
            if !visible {
                show_main(&app);
            } else if !window.is_focused().unwrap_or(false) {
                // Buried behind other windows: flash the taskbar button or bounce the dock
                // icon instead of stealing focus.
                let _ =
                    window.request_user_attention(Some(tauri::UserAttentionType::Informational));
            }
        }
    }
    let key = format!(
        "{:?} {:?}",
        backups
            .iter()
            .map(|b| (&b.id, &b.label, b.running))
            .collect::<Vec<_>>(),
        drive
    );
    if current.menu_key == key {
        if let Some(item) = &current.status {
            let _ = item.set_text(&text);
        }
        return;
    }
    if let (Ok((menu, status)), Some(tray)) = (
        tray_menu(&app, &text, &backups, drive.as_deref()),
        app.tray_by_id("main"),
    ) {
        let _ = tray.set_menu(Some(menu));
        current.status = Some(status);
        current.menu_key = key;
    }
}

/// Status line; the plugged-in drive's name, then "Back up "<name>"" per backup on it, "Back up
/// all" when there are several, and "Eject"; Open; Quit.
fn tray_menu(
    app: &AppHandle,
    text: &str,
    backups: &[TrayBackup],
    drive: Option<&str>,
) -> tauri::Result<(Menu<tauri::Wry>, MenuItem<tauri::Wry>)> {
    let item = |id: String, label: String, enabled: bool| {
        MenuItem::with_id(app, id, label, enabled, None::<&str>)
    };
    let status = item("status".into(), text.into(), false)?;
    let menu = Menu::new(app)?;
    menu.append(&status)?;
    menu.append(&PredefinedMenuItem::separator(app)?)?;
    if let Some(name) = drive {
        menu.append(&item("drive".into(), name.into(), false)?)?;
    }
    for b in backups {
        menu.append(&item(
            format!("backup:{}", b.id),
            tr("tray_back_up_name", &[("name", &b.label)]),
            !b.running,
        )?)?;
    }
    if backups.len() > 1 {
        menu.append(&item(
            "backup-all".into(),
            t("back_up_all"),
            backups.iter().any(|b| !b.running),
        )?)?;
    }
    if let Some(name) = drive {
        let busy = backups.iter().any(|b| b.running);
        menu.append(&item(
            "eject".into(),
            tr("tray_eject_name", &[("name", name)]),
            !busy,
        )?)?;
    }
    if drive.is_some() || !backups.is_empty() {
        menu.append(&PredefinedMenuItem::separator(app)?)?;
    }
    menu.append(&item("open".into(), t("tray_open"), true)?)?;
    menu.append(&item("quit".into(), t("tray_quit"), true)?)?;
    Ok((menu, status))
}

#[tauri::command]
async fn select_folder(app: AppHandle) -> Option<String> {
    let (tx, rx) = oneshot::channel::<Option<String>>();
    app.dialog().file().pick_folder(move |path| {
        let selection = path
            .and_then(|path| path.into_path().ok())
            .map(|path| path.to_string_lossy().to_string());
        let _ = tx.send(selection);
    });
    rx.await.unwrap_or(None)
}

/// Asks where to save the full log for a problem report (the dialog asks before replacing a
/// file). None: cancelled. The agent writes the file.
#[tauri::command]
async fn pick_log_file(app: AppHandle) -> Option<String> {
    let (tx, rx) = oneshot::channel::<Option<String>>();
    let mut dialog = app
        .dialog()
        .file()
        .set_file_name("Aegis log.txt")
        .add_filter("Text", &["txt"]);
    if let Ok(dir) = app.path().document_dir() {
        dialog = dialog.set_directory(dir);
    }
    dialog.save_file(move |path| {
        let path = path
            .and_then(|path| path.into_path().ok())
            .map(|path| path.to_string_lossy().to_string());
        let _ = tx.send(path);
    });
    rx.await.unwrap_or(None)
}

/// Whether the desktop prefers a dark theme (None: no preference / unknown). Linux only: there the
/// web view's prefers-color-scheme and Tauri's theme check both miss many dark themes.
#[tauri::command]
fn system_dark() -> Option<bool> {
    #[cfg(target_os = "linux")]
    {
        use zbus::zvariant::Value;
        let conn = zbus::blocking::Connection::session().ok()?;
        let reply = conn
            .call_method(
                Some("org.freedesktop.portal.Desktop"),
                "/org/freedesktop/portal/desktop",
                Some("org.freedesktop.portal.Settings"),
                "Read",
                &("org.freedesktop.appearance", "color-scheme"),
            )
            .ok()?;
        let body = reply.body();
        let mut value: Value = body.deserialize().ok()?;
        // Read wraps the setting in one or two extra variants.
        while let Value::Value(inner) = value {
            value = *inner;
        }
        match u32::try_from(value).ok()? {
            1 => Some(true),
            2 => Some(false),
            _ => None,
        }
    }
    #[cfg(not(target_os = "linux"))]
    None
}

#[tauri::command]
fn is_dev_build() -> bool {
    cfg!(debug_assertions)
}

/// The Microsoft Store build, which hides the update settings: the Store updates Aegis.
#[tauri::command]
fn is_store_build() -> bool {
    cfg!(feature = "store")
}

#[tauri::command]
fn toggle_devtools(app: AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        if window.is_devtools_open() {
            window.close_devtools();
        } else {
            window.open_devtools();
        }
    }
}

struct NoTray;

/// Passed by the login item so Aegis starts quietly in the tray.
const MINIMIZED_ARG: &str = "--minimized";

#[cfg(not(all(feature = "store", windows)))]
#[tauri::command]
fn get_autostart(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[cfg(not(all(feature = "store", windows)))]
#[tauri::command]
fn set_autostart(app: AppHandle, enabled: bool) -> Result<(), String> {
    let launcher = app.autolaunch();
    let res = if enabled {
        launcher.enable()
    } else {
        launcher.disable()
    };
    res.map_err(|e| e.to_string())
}

/// Start at login by default (plug-in backups need Aegis running); only once, so user opt-out sticks.
fn default_autostart_once(app: &AppHandle) {
    let Ok(dir) = app.path().app_config_dir() else {
        return;
    };
    let flag = dir.join("autostart-initialized");
    if flag.exists() {
        return;
    }
    let _ = std::fs::create_dir_all(&dir);
    #[cfg(not(all(feature = "store", windows)))]
    let enabled = app.autolaunch().enable().is_ok();
    #[cfg(all(feature = "store", windows))]
    let enabled = startup_task::set_autostart(true).is_ok();
    if enabled {
        let _ = std::fs::write(flag, b"");
    }
}

fn show_main(app: &AppHandle) {
    if let Some(window) = app.get_webview_window("main") {
        // GNOME ignores un-minimize and raise requests from a background app (focus-stealing
        // prevention); hiding and showing the window again brings it to the front.
        if window.is_minimized().unwrap_or(false) || !window.is_focused().unwrap_or(false) {
            let _ = window.hide();
        }
        let _ = window.show();
        let _ = window.unminimize();
        let _ = window.set_focus();
    }
}

/// Tray icon keeps Aegis running (and watching for drives) after the window closes.
fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let (menu, status) = tray_menu(app, &t("tray_running"), &[], None)?;
    app.manage(TrayState(std::sync::Mutex::new(Tray {
        status: Some(status),
        icon: "idle".into(),
        ..Default::default()
    })));
    let tray = TrayIconBuilder::with_id("main")
        .tooltip("Aegis")
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| {
            let id = event.id.as_ref();
            // The frontend runs the normal flows (may need to ask for the passphrase), so show it.
            if let Some(backup) = id.strip_prefix("backup:") {
                show_main(app);
                let _ = app.emit("tray-backup", Some(backup.to_string()));
            }
            match id {
                "open" => show_main(app),
                "backup-all" => {
                    show_main(app);
                    let _ = app.emit("tray-backup", None::<String>);
                }
                // The tray choice is the confirmation; the result comes as a notification.
                "eject" => {
                    let _ = app.emit("tray-eject", ());
                }
                "quit" => app.exit(0),
                _ => {}
            }
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                ..
            } = event
            {
                show_main(tray.app_handle());
            }
        });
    // macOS menu bar: a black glyph the system recolours for light/dark. Elsewhere the colour
    // mark, which reads on both light and dark panels.
    let tray = tray.icon(Image::from_bytes(tray_icon("idle"))?);
    #[cfg(target_os = "macos")]
    let tray = tray.icon_as_template(true);
    tray.build(app)?;
    Ok(())
}

fn main() {
    // Guard must live for the whole process so file logs flush.
    let _log_guard = aegis_agent::init_logging();
    // Must be first: a second launch just focuses the running window.
    let builder =
        tauri::Builder::default().plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            show_main(app)
        }));
    #[cfg(not(all(feature = "store", windows)))]
    let builder = builder.plugin(tauri_plugin_autostart::init(
        MacosLauncher::LaunchAgent,
        Some(vec![MINIMIZED_ARG]),
    ));
    let builder = builder.plugin(tauri_plugin_dialog::init());
    #[cfg(not(feature = "store"))]
    let builder = builder.plugin(tauri_plugin_updater::Builder::new().build());
    builder
        .invoke_handler(tauri::generate_handler![
            select_folder,
            pick_log_file,
            open_path,
            is_dev_build,
            is_store_build,
            system_dark,
            toggle_devtools,
            #[cfg(not(all(feature = "store", windows)))]
            get_autostart,
            #[cfg(not(all(feature = "store", windows)))]
            set_autostart,
            #[cfg(all(feature = "store", windows))]
            startup_task::get_autostart,
            #[cfg(all(feature = "store", windows))]
            startup_task::set_autostart,
            open_logs,
            set_tray_status,
            sheet_print::save_sheet_pdf,
            sheet_print::print_sheet,
            #[cfg(not(feature = "store"))]
            updater::install_update
        ])
        .manage(sheet_print::PendingSheet::default())
        .register_uri_scheme_protocol(sheet_print::SCHEME, sheet_print::serve)
        .setup(|app| {
            // Embedded agent: if the port is taken, a standalone agent service is already running; use it.
            let kit_dir = app
                .path()
                .resource_dir()
                .ok()
                .map(|d| d.join("restore-kit"));
            tauri::async_runtime::spawn(async move {
                if let Err(err) = aegis_agent::run(kit_dir).await {
                    eprintln!("Embedded agent not started: {:#}", err);
                }
            });
            #[cfg(not(all(feature = "store", windows)))]
            default_autostart_once(app.handle());
            // Off the main thread: it waits on Windows.
            #[cfg(all(feature = "store", windows))]
            {
                let app = app.handle().clone();
                tauri::async_runtime::spawn_blocking(move || {
                    default_autostart_once(&app);
                    tracing::info!("start at login: {}", startup_task::get_autostart());
                });
            }
            #[cfg(not(feature = "store"))]
            updater::spawn(app.handle().clone());
            let tray_ok = match build_tray(app.handle()) {
                Ok(()) => true,
                Err(err) => {
                    // No tray (e.g. some Linux desktops): closing the window quits instead.
                    eprintln!("Tray unavailable: {}", err);
                    app.manage(NoTray);
                    false
                }
            };
            let quiet = std::env::args().any(|a| a == MINIMIZED_ARG);
            // The startup task can't pass arguments.
            #[cfg(all(feature = "store", windows))]
            let quiet = quiet || startup_task::launched_at_login();
            if !tray_ok || !quiet {
                show_main(app.handle());
            }
            Ok(())
        })
        .on_window_event(|window, event| {
            if let WindowEvent::CloseRequested { api, .. } = event {
                if window.try_state::<NoTray>().is_none() {
                    api.prevent_close();
                    let _ = window.hide();
                }
            }
        })
        .run(tauri::generate_context!())
        .expect("error while running Aegis UI");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_opens_once_per_problem() {
        let mut seen = HashSet::new();
        let full = vec!["b1:drive_full".to_string()];
        assert!(first_seen(&mut seen, &full));
        assert!(!first_seen(&mut seen, &full), "same problem again");
        assert!(!first_seen(&mut seen, &[]), "no problems");
        let both = vec![
            "b1:drive_full".to_string(),
            "b2:wrong_passphrase".to_string(),
        ];
        assert!(
            first_seen(&mut seen, &both),
            "a new one next to a known one"
        );
        assert!(!first_seen(&mut seen, &both));
        let mut seen = HashSet::new();
        assert!(first_seen(&mut seen, &both), "two new at once");
        assert!(!first_seen(&mut seen, &both[..1]), "first alone after both");
        assert!(
            !first_seen(&mut seen, &both[1..]),
            "second alone after both"
        );
    }
}

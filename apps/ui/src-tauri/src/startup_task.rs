//! Start at login for the Microsoft Store package. A packaged app's registry writes stay inside
//! the package, so the usual login item never runs; the package declares a startup task instead
//! (apps/ui/msix/AppxManifest.xml) and the Settings switch turns it on and off.

use windows::core::HSTRING;
use windows::ApplicationModel::Activation::ActivationKind;
use windows::ApplicationModel::{AppInstance, StartupTask, StartupTaskState};

/// The TaskId in the package manifest.
const TASK_ID: &str = "AegisStartup";

fn task() -> windows::core::Result<StartupTask> {
    StartupTask::GetAsync(&HSTRING::from(TASK_ID))?.get()
}

fn is_on(state: StartupTaskState) -> bool {
    state == StartupTaskState::Enabled || state == StartupTaskState::EnabledByPolicy
}

// `async`: run off the main thread, which the waits on Windows would otherwise block.
#[tauri::command(async)]
pub fn get_autostart() -> bool {
    task().and_then(|t| t.State()).is_ok_and(is_on)
}

/// Fails when Windows keeps the task off: the user turned it off in Windows' own settings, or a
/// policy did.
#[tauri::command(async)]
pub fn set_autostart(enabled: bool) -> Result<(), String> {
    let task = task().map_err(|e| e.to_string())?;
    if !enabled {
        return task.Disable().map_err(|e| e.to_string());
    }
    let state = task
        .RequestEnableAsync()
        .and_then(|op| op.get())
        .map_err(|e| e.to_string())?;
    if is_on(state) {
        Ok(())
    } else {
        Err(format!(
            "Windows kept start at login off (state {})",
            state.0
        ))
    }
}

/// Whether Windows started Aegis through the startup task (the task can't pass `--minimized`).
pub fn launched_at_login() -> bool {
    AppInstance::GetActivatedEventArgs()
        .and_then(|args| args.Kind())
        .is_ok_and(|kind| kind == ActivationKind::StartupTask)
}

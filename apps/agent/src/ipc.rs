use crate::backup::run_backup;
use crate::config::sanitize_label;
use crate::config::{AgentConfig, BackupOptions, BackupSource, RestoreTest, TrustedDrive};
use crate::devices;
use crate::drive::{
    create_instance, ensure_writable_format, read_instance, read_marker, register_instance,
    write_marker, DriveMarker,
};
use crate::keychain;
use crate::keys::{forget_if_stale, remember_typed, resolve_passphrase};
use crate::logging::Redact;
use crate::recovery::export_recovery_kit;
use crate::restic::Restic;
use crate::restore_test::{Checked, LocalProblem};
use crate::state::{BackupProgress, DriveStatus, RunResult, SharedState};
use crate::usb::resolve_device_for_mount;
use anyhow::Context;
use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::{get, post};
use axum::{Json, Router};
use rand::distributions::Alphanumeric;
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::path::{Path as FsPath, PathBuf};
use std::process::Stdio;
use tokio_util::sync::CancellationToken;
use tower_http::cors::{AllowOrigin, Any, CorsLayer};
use tracing::{debug, error};

mod drives;
mod restore;
mod setup;
use drives::{
    delete_backup, discontinue_drive, eject_drive, format_drive, mount_drive, update_drive,
};
use restore::{
    browse_snapshot, cancel_restore, check_thoroughly, list_snapshots, restore_snapshot,
    snapshot_stats, test_restore,
};
use setup::setup_drive;

fn default_drive_label(config: &AgentConfig) -> String {
    let mut rng = rand::thread_rng();
    for _ in 0..20 {
        let suffix: String = (0..6)
            .map(|_| char::from(rng.sample(Alphanumeric)))
            .collect::<String>()
            .to_lowercase();
        let label = format!("backup-{}", suffix);
        if !config.label_exists(&label, None) {
            return label;
        }
    }
    format!("backup-{}", rng.gen::<u32>() % 1_000_000)
}

#[derive(Debug, Serialize)]
struct TrustedDriveSummary {
    drive_id: String,
    label: String,
    /// True if this drive is currently connected (plugged in and mounted).
    is_connected: bool,
    /// When a backup to this drive last completed (epoch seconds); None if never.
    last_backup_epoch: Option<u64>,
    backup_source_labels: Vec<String>,
    /// Full sources (label + path) for UI display and open-folder.
    backup_sources: Vec<BackupSource>,
    /// Result of its last restore check; None if never checked.
    #[serde(skip_serializing_if = "Option::is_none")]
    restore_test: Option<RestoreTest>,
    options: BackupOptions,
    /// This computer made a recovery passphrase for it; a new one replaces it.
    recovery_passphrase: bool,
}

#[derive(Debug, Serialize)]
struct StatusResponse {
    first_run: bool,
    drive: DriveStatus,
    /// The latest run of any backup (before `last_runs`).
    last_run: Option<RunResult>,
    /// The latest run of each backup (key = drive_id).
    last_runs: std::collections::HashMap<String, RunResult>,
    /// Backups the user stopped (POST /v1/backup/cancel) since their last run.
    stopped_drive_ids: Vec<String>,
    /// True if any backup is currently running.
    running: bool,
    /// Drive IDs with a backup in progress (enables UI to show per-drive state).
    running_drive_ids: Vec<String>,
    /// Backups whose restore check is running.
    restore_test_drive_ids: Vec<String>,
    /// Backups whose thorough check (POST /v1/drives/check-thoroughly) is running.
    thorough_check_drive_ids: Vec<String>,
    restic_available: bool,
    config: ConfigSummary,
    trusted_drives: Vec<TrustedDriveSummary>,
    /// Progress per drive (key = drive_id).
    backup_progress: std::collections::HashMap<String, BackupProgress>,
}

#[derive(Debug, Serialize)]
struct DevicesResponse {
    devices: Vec<devices::DeviceInfo>,
}

#[derive(Debug, Serialize)]
struct PreflightResponse {
    restic: bool,
    can_list: bool,
    can_mount: bool,
    can_format: bool,
    can_wipe: bool,
    platform: String,
}

#[derive(Debug, Serialize)]
struct ConfigSummary {
    backup_sources: Vec<String>,
    paranoid_mode: bool,
    update_policy: crate::config::UpdatePolicy,
    beta_updates: bool,
    /// Saved choice (None = the computer's language).
    language: Option<String>,
}

/// Partial update: each settings page sends only its own fields; missing ones are kept.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct ConfigUpdateRequest {
    backup_sources: Option<Vec<BackupSource>>,
    paranoid_mode: Option<bool>,
    /// "system" or a language from `i18n::languages()`.
    language: Option<String>,
    update_policy: Option<crate::config::UpdatePolicy>,
    beta_updates: Option<bool>,
}

impl ConfigUpdateRequest {
    fn apply(self, config: &mut crate::config::AgentConfig) {
        if let Some(lang) = self.language {
            config.language = crate::i18n::is_offered(&lang).then_some(lang);
            crate::i18n::set_language(config.language.as_deref());
        }
        if let Some(sources) = self.backup_sources {
            config.backup_sources = sources
                .into_iter()
                .map(|s| BackupSource {
                    label: sanitize_label(&s.label).unwrap_or_else(|| "Source".to_string()),
                    path: s.path,
                })
                .collect();
        }
        if let Some(paranoid) = self.paranoid_mode {
            config.paranoid_mode = paranoid;
        }
        if let Some(policy) = self.update_policy {
            config.update_policy = policy;
        }
        if let Some(beta) = self.beta_updates {
            config.beta_updates = Some(beta);
        }
        config.enforce_security_invariants();
    }
}

/// Partial update of one backup's options: missing fields are kept.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct OptionsUpdate {
    include_patterns: Option<Vec<String>>,
    exclude_patterns: Option<Vec<String>>,
    retention: Option<crate::retention::RetentionPolicy>,
    quick_verify: Option<bool>,
    deep_verify: Option<bool>,
    delete_oldest_when_full: Option<bool>,
    auto_backup_on_insert: Option<bool>,
    remember_passphrase: Option<bool>,
    reminder_days: Option<u32>,
    backup_interval_hours: Option<u32>,
}

/// Applies `update` to the backup `drive_id` only. Returns true if that backup's saved
/// passphrase must be deleted (remember was turned off).
fn apply_options(config: &mut AgentConfig, drive_id: &str, update: OptionsUpdate) -> bool {
    let Some(drive) = config.trusted_drives.get_mut(drive_id) else {
        return false;
    };
    let options = &mut drive.options;
    macro_rules! set {
        ($($field:ident),*) => { $(if let Some(v) = update.$field { options.$field = v; })* };
    }
    let touched_remember = update.remember_passphrase.is_some();
    set!(
        include_patterns,
        exclude_patterns,
        retention,
        quick_verify,
        deep_verify,
        delete_oldest_when_full,
        auto_backup_on_insert,
        remember_passphrase,
        reminder_days,
        backup_interval_hours
    );
    config.enforce_security_invariants();
    touched_remember && !config.trusted_drives[drive_id].options.remember_passphrase
}

#[derive(Debug, Deserialize)]
struct BackupRequest {
    drive_id: String,
    passphrase: Option<String>,
}

#[derive(Debug, Serialize)]
struct BackupStartResponse {
    status: String,
}

#[derive(Debug, Deserialize)]
struct RecoveryKitRequest {
    drive_id: String,
    destination_dir: String,
}

#[derive(Debug, Serialize)]
struct RecoveryKitResponse {
    status: String,
}

/// Undoes the `drive_setups` count taken by a request handler, on every return path.
struct BusyGuard(SharedState);

impl Drop for BusyGuard {
    fn drop(&mut self) {
        let state = self.0.clone();
        tokio::spawn(async move { state.write().await.drive_setups -= 1 });
    }
}

pub(crate) fn updating() -> (StatusCode, String) {
    (
        StatusCode::SERVICE_UNAVAILABLE,
        crate::i18n::t("aegis_is_installing_an_update"),
    )
}

#[derive(Debug, Deserialize)]
struct MaintenanceRequest {
    hold: bool,
}

/// The app takes a hold before installing an update and releases it if the install fails.
/// Taking it fails while a backup, restore or drive setup runs; while held, none can start.
async fn maintenance(
    State(state): State<SharedState>,
    Json(req): Json<MaintenanceRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    let mut guard = state.write().await;
    if req.hold && guard.is_busy() {
        return Err((
            StatusCode::CONFLICT,
            crate::i18n::t("a_backup_or_restore_is_running"),
        ));
    }
    guard.update_hold = req.hold;
    tracing::info!("update hold: {}", req.hold);
    Ok(StatusCode::NO_CONTENT)
}

/// Where Aegis's source code lives; Settings > About opens it.
const SOURCE_CODE_URL: &str = "https://github.com/stcksmsh/aegis";

/// Empty, but required: a JSON body makes a cross-origin call need a preflight, which the
/// CORS layer refuses for other sites.
#[derive(Deserialize)]
pub(crate) struct SourceCodeRequest {}

/// Where Aegis is downloaded; "Reinstall Aegis" opens it when its backup program is missing.
const DOWNLOAD_URL: &str = "https://kostavukicevic.com/aegis/";

/// Opens the source code page in the default browser. The address is fixed: nothing from the
/// request reaches the command.
async fn open_source_code(
    Json(SourceCodeRequest {}): Json<SourceCodeRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    open_page(SOURCE_CODE_URL)
}

/// The same for the download page (same empty body).
async fn open_download_page(
    Json(SourceCodeRequest {}): Json<SourceCodeRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    open_page(DOWNLOAD_URL)
}

pub(crate) fn open_page(url: &str) -> Result<StatusCode, (StatusCode, String)> {
    #[cfg(target_os = "linux")]
    let program = "xdg-open";
    #[cfg(target_os = "macos")]
    let program = "open";
    #[cfg(windows)]
    let program = "explorer";
    crate::command(program)
        .arg(url)
        .spawn()
        .map(|_| StatusCode::NO_CONTENT)
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                crate::i18n::t("couldn_t_open_the_web_page"),
            )
        })
}

// No Debug: the request may carry the passphrase.
#[derive(Deserialize)]
struct SheetRequest {
    drive_id: String,
    /// Sent right after setup, so the sheet shows it; without it the sheet has a line to write
    /// it on by hand.
    #[serde(default)]
    passphrase: Option<String>,
    /// "recovery": the passphrase sent is the recovery one, and the sheet is titled so.
    #[serde(default)]
    kind: Option<String>,
}

#[derive(Debug, Serialize)]
struct SheetResponse {
    html: String,
}

#[derive(Serialize)]
struct SuggestionResponse {
    passphrase: String,
}

/// A fresh passphrase suggestion for a new backup. Never logged.
async fn suggest_passphrase() -> Json<SuggestionResponse> {
    Json(SuggestionResponse {
        passphrase: crate::passphrase::suggest(),
    })
}

/// A printable passphrase sheet for one backup, as an HTML page (the UI shows and prints it).
async fn passphrase_sheet(
    State(state): State<SharedState>,
    Json(req): Json<SheetRequest>,
) -> Result<Json<SheetResponse>, (StatusCode, String)> {
    let (label, drive_label) = {
        let guard = state.read().await;
        let drive = guard
            .config
            .restorable(&req.drive_id)
            .ok_or((StatusCode::NOT_FOUND, crate::i18n::t("drive_not_found")))?;
        let marker_label = guard
            .drive_status
            .has_instance(&req.drive_id)
            .then(|| guard.drive_status.mount_path.clone())
            .flatten()
            .and_then(|m| read_marker(FsPath::new(&m)).ok().flatten())
            .and_then(|m| m.label);
        (drive.label.clone().unwrap_or_default(), marker_label)
    };
    let created = chrono_free_date();
    let html = crate::sheet::render(&crate::sheet::SheetInfo {
        instance_id: &req.drive_id,
        label: &label,
        drive_label: drive_label.as_deref(),
        created: &created,
        passphrase: req.passphrase.as_deref(),
        recovery: req.kind.as_deref() == Some("recovery"),
    });
    Ok(Json(SheetResponse { html }))
}

/// Today's date as YYYY-MM-DD (UTC), without a date library.
fn chrono_free_date() -> String {
    let days = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs() / 86_400)
        .unwrap_or(0) as i64;
    ymd(days)
}

/// Days since 1970-01-01 → YYYY-MM-DD (Howard Hinnant's civil_from_days).
fn ymd(days: i64) -> String {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{y:04}-{m:02}-{d:02}")
}

pub const API_ADDR: &str = "127.0.0.1:7878";

/// Origins of the bundled Tauri webview (Linux/macOS use tauri://, Windows http(s)://tauri.localhost).
const ALLOWED_ORIGINS: [&str; 3] = [
    "tauri://localhost",
    "http://tauri.localhost",
    "https://tauri.localhost",
];

/// Reject requests whose Host header is not loopback (blocks DNS-rebinding from web pages).
async fn check_host(
    req: axum::extract::Request,
    next: axum::middleware::Next,
) -> Result<axum::response::Response, StatusCode> {
    let host = req
        .headers()
        .get(axum::http::header::HOST)
        .and_then(|h| h.to_str().ok())
        .unwrap_or("");
    if host_allowed(host) {
        Ok(next.run(req).await)
    } else {
        Err(StatusCode::FORBIDDEN)
    }
}

fn host_allowed(host: &str) -> bool {
    let name = host.rsplit_once(':').map_or(host, |(name, _)| name);
    matches!(name, "127.0.0.1" | "localhost")
}

pub async fn serve(listener: tokio::net::TcpListener, state: SharedState) -> anyhow::Result<()> {
    let cors = CorsLayer::new()
        .allow_origin(AllowOrigin::list(
            ALLOWED_ORIGINS.map(axum::http::HeaderValue::from_static),
        ))
        .allow_methods(Any)
        .allow_headers(Any);
    let app = Router::new()
        .route("/v1/status", get(get_status))
        .route("/v1/i18n", get(get_i18n))
        .route("/v1/devices", get(list_devices))
        .route("/v1/folders/size", post(folder_size))
        .route("/v1/preflight", get(preflight))
        .route("/v1/config", post(update_config))
        .route("/v1/drives/setup", post(setup_drive))
        .route("/v1/drives/mount", post(mount_drive))
        .route("/v1/drives/format", post(format_drive))
        .route("/v1/backup/run", post(start_backup))
        .route("/v1/backup/cancel", post(crate::backup::cancel_backup))
        .route("/v1/snapshots", post(list_snapshots))
        .route("/v1/snapshots/stats", post(snapshot_stats))
        .route("/v1/snapshots/browse", post(browse_snapshot))
        .route("/v1/restore", post(restore_snapshot))
        .route("/v1/restore/cancel", post(cancel_restore))
        .route("/v1/restore/test", post(test_restore))
        .route("/v1/drives/check-thoroughly", post(check_thoroughly))
        .route("/v1/recovery-kit", post(export_recovery))
        .route("/v1/drives/eject", post(eject_drive))
        .route("/v1/drives/discontinue", post(discontinue_drive))
        .route("/v1/drives/delete-backup", post(delete_backup))
        .route("/v1/drives/update", post(update_drive))
        .route(
            "/v1/drives/confirm-changes",
            post(crate::backup::confirm_changes),
        )
        .route("/v1/drives/passphrase-sheet", post(passphrase_sheet))
        .route(
            "/v1/drives/recovery-passphrase",
            post(crate::keys::recovery_passphrase),
        )
        .route(
            "/v1/drives/change-passphrase",
            post(crate::keys::change_passphrase),
        )
        .route("/v1/passphrase-suggestion", post(suggest_passphrase))
        .route("/v1/maintenance", post(maintenance))
        .route("/v1/source-code", post(open_source_code))
        .route("/v1/download-page", post(open_download_page))
        .route("/v1/report", get(crate::report::get_report))
        .route("/v1/report/save", post(crate::report::save_report))
        .route("/v1/report/open", post(crate::report::open_report))
        .route("/v1/support-page", post(crate::report::open_support_page))
        .with_state(state)
        .layer(cors)
        .layer(axum::middleware::from_fn(check_host));

    axum::serve(listener, app).await?;
    Ok(())
}

async fn list_devices(
    State(_state): State<SharedState>,
) -> Result<Json<DevicesResponse>, (StatusCode, String)> {
    debug!("list_devices: request");
    let devices = devices::list_removable_devices().map_err(|e| {
        tracing::error!("list_devices: scan failed error={}", e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("something_went_wrong_please_tr"),
        )
    })?;
    debug!("list_devices: returning {} device(s)", devices.len());
    Ok(Json(DevicesResponse { devices }))
}

#[derive(Debug, Deserialize)]
struct FolderSizeRequest {
    path: String,
}

/// Measuring a folder stops after this; a bigger one is reported as "at least".
const FOLDER_SIZE_LIMIT: std::time::Duration = std::time::Duration::from_secs(10);

/// Size and file count of a folder the user may back up (`~/` or absolute path).
async fn folder_size(
    Json(req): Json<FolderSizeRequest>,
) -> Result<Json<crate::backup::FolderSize>, (StatusCode, String)> {
    let path = crate::backup::expand_home(&req.path);
    if !path.is_absolute() || !path.is_dir() {
        return Err((StatusCode::BAD_REQUEST, "not a folder".to_string()));
    }
    let deadline = std::time::Instant::now() + FOLDER_SIZE_LIMIT;
    tokio::task::spawn_blocking(move || crate::backup::measure_folder(&path, Some(deadline)))
        .await
        .ok()
        .and_then(Result::ok)
        .map(Json)
        .ok_or_else(|| (StatusCode::BAD_REQUEST, "folder can't be read".to_string()))
}

#[cfg(target_os = "linux")]
fn drive_tool_capabilities() -> (bool, bool, bool) {
    let lsblk = which::which("lsblk").is_ok();
    let udisksctl = which::which("udisksctl").is_ok();
    let mkfs_exfat = which::which("mkfs.exfat").is_ok() || which::which("mkfs.exfatfs").is_ok();
    let pkexec = which::which("pkexec").is_ok();
    let can_list = lsblk;
    let can_mount = udisksctl && lsblk;
    let can_format = devices::udisksctl_supports_format() || (mkfs_exfat && pkexec);
    (can_list, can_mount, can_format)
}

#[cfg(target_os = "linux")]
fn platform_name() -> &'static str {
    "linux"
}
#[cfg(target_os = "macos")]
fn platform_name() -> &'static str {
    "macos"
}
#[cfg(target_os = "windows")]
fn platform_name() -> &'static str {
    "windows"
}

async fn preflight(State(state): State<SharedState>) -> Json<PreflightResponse> {
    let guard = state.read().await;
    let restic = Restic::resolve(guard.config.restic_path.as_deref()).is_ok();
    #[cfg(target_os = "linux")]
    let (can_list, can_mount, can_format) = drive_tool_capabilities();
    #[cfg(not(target_os = "linux"))]
    let (can_list, can_mount, can_format) = (true, true, true);
    let can_wipe = cfg!(target_os = "linux") && which::which("pkexec").is_ok();
    Json(PreflightResponse {
        restic,
        can_list,
        can_mount,
        can_format,
        can_wipe,
        platform: platform_name().to_string(),
    })
}

/// Default folders keep their English name in the config; show them in the current language.
pub(crate) fn display_label(s: &BackupSource) -> String {
    match (s.label.as_str(), s.path.as_str()) {
        ("Documents", "~/Documents") => crate::i18n::t("documents"),
        ("Pictures", "~/Pictures") => crate::i18n::t("pictures"),
        ("Desktop", "~/Desktop") => crate::i18n::t("desktop"),
        (label, _) => label.to_string(),
    }
}

/// Every text in the current language (English where a translation is missing), and the
/// languages the user can pick.
async fn get_i18n() -> Json<serde_json::Value> {
    let lang = crate::i18n::language();
    let languages: Vec<_> = crate::i18n::languages()
        .into_iter()
        .map(|(code, name)| serde_json::json!({ "code": code, "name": name }))
        .collect();
    Json(serde_json::json!({
        "lang": lang,
        "strings": crate::i18n::catalog(lang),
        "languages": languages,
    }))
}

async fn get_status(State(state): State<SharedState>) -> Json<StatusResponse> {
    let guard = state.read().await;
    let config = &guard.config;
    let restic_available = Restic::resolve(config.restic_path.as_deref()).is_ok();
    let summary = ConfigSummary {
        backup_sources: config.backup_sources.iter().map(display_label).collect(),
        paranoid_mode: config.paranoid_mode,
        update_policy: config.update_policy,
        beta_updates: config.beta_updates.unwrap_or(false),
        language: config.language.clone(),
    };
    let trusted_drives: Vec<TrustedDriveSummary> = config
        .trusted_drives
        .iter()
        .map(|(id, d)| {
            let label = d.label.clone().unwrap_or_else(|| {
                format!("drive-{}", d.drive_id.chars().take(8).collect::<String>())
            });
            let is_connected = guard.drive_status.has_instance(id);
            let sources = config.backup_sources_for_drive(id);
            let backup_source_labels = sources.iter().map(display_label).collect();
            let backup_sources = sources
                .into_iter()
                .map(|s| BackupSource {
                    label: display_label(&s),
                    path: s.path,
                })
                .collect();
            TrustedDriveSummary {
                drive_id: id.clone(),
                label,
                is_connected,
                last_backup_epoch: d.last_backup_epoch,
                backup_source_labels,
                backup_sources,
                restore_test: d.restore_test,
                options: d.options.clone(),
                recovery_passphrase: d.recovery_key_id.is_some(),
            }
        })
        .collect();
    let mut drive_status = guard.drive_status.clone();
    if drive_status.connected && drive_status.trusted {
        if let Some(ref mount) = drive_status.mount_path {
            if let Some((free, total)) = crate::usb::disk_space_for_mount(FsPath::new(mount)) {
                drive_status.free_bytes = Some(free);
                drive_status.total_bytes = Some(total);
            }
        }
    }
    Json(StatusResponse {
        first_run: config.is_first_run(),
        drive: drive_status,
        last_run: guard.last_run.clone(),
        last_runs: guard.last_runs.clone(),
        stopped_drive_ids: guard.stopped_backups.keys().cloned().collect(),
        running: !guard.running_drive_ids.is_empty(),
        running_drive_ids: guard.running_drive_ids.iter().cloned().collect(),
        restore_test_drive_ids: guard.restore_tests.keys().cloned().collect(),
        thorough_check_drive_ids: guard.thorough_checks.keys().cloned().collect(),
        restic_available,
        config: summary,
        trusted_drives,
        backup_progress: guard.backup_progress.clone(),
    })
}

async fn update_config(
    State(state): State<SharedState>,
    Json(req): Json<ConfigUpdateRequest>,
) -> Result<Json<StatusResponse>, (StatusCode, String)> {
    let mut guard = state.write().await;
    req.apply(&mut guard.config);

    if guard.config.paranoid_mode {
        for drive_id in guard.config.trusted_drives.keys() {
            let _ = keychain::delete_passphrase(drive_id);
        }
    }

    // Avoid returning raw errors to the UI to prevent leaking paths.
    guard.config.save().map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("couldn_t_save_settings_check_f"),
        )
    })?;
    drop(guard);
    Ok(get_status(State(state)).await)
}

async fn start_backup(
    State(state): State<SharedState>,
    Json(req): Json<BackupRequest>,
) -> Result<Json<BackupStartResponse>, (StatusCode, String)> {
    let config = { state.read().await.config.clone() };
    if !config.trusted_drives.contains_key(&req.drive_id) {
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("this_drive_isn_t_set_up_in_aeg"),
        ));
    }
    let typed = req.passphrase.clone();
    let passphrase = resolve_passphrase(&config, &req.drive_id, req.passphrase)?;
    let mount_path = ensure_mounted_drive(&state, &req.drive_id).await?;

    {
        let mut guard = state.write().await;
        if guard.update_hold {
            return Err(updating());
        }
        // Checked and taken under one lock, so a passphrase change can't start in between.
        if !guard.running_drive_ids.insert(req.drive_id.clone()) {
            return Err((
                StatusCode::CONFLICT,
                crate::i18n::t("a_backup_to_this_drive_is_alre"),
            ));
        }
    }
    let state_clone = state.clone();
    let drive_id = req.drive_id.clone();
    let mount = PathBuf::from(mount_path);
    tokio::spawn(async move {
        let result = run_backup(state_clone.clone(), drive_id.clone(), mount, passphrase).await;
        {
            let mut guard = state_clone.write().await;
            guard.running_drive_ids.remove(&drive_id);
            guard.backup_progress.remove(&drive_id);
            guard.running_cancel_tokens.remove(&drive_id);
        }
        match result {
            Ok(_) => remember_typed(&state_clone, &drive_id, typed).await,
            Err(err) => {
                forget_if_stale(&drive_id, typed.is_some(), &err);
                error!("Manual backup failed: {}", Redact::new(err));
            }
        }
    });

    Ok(Json(BackupStartResponse {
        status: "started".to_string(),
    }))
}

pub(crate) fn in_use() -> (StatusCode, String) {
    (
        StatusCode::CONFLICT,
        crate::i18n::t("wait_until_this_backup_s_backu"),
    )
}

async fn export_recovery(
    State(state): State<SharedState>,
    Json(req): Json<RecoveryKitRequest>,
) -> Result<Json<RecoveryKitResponse>, (StatusCode, String)> {
    let config = { state.read().await.config.clone() };
    let drive = config.trusted_drives.get(&req.drive_id).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            crate::i18n::t("this_drive_isn_t_set_up_in_aeg"),
        )
    })?;

    export_recovery_kit(drive, &crate::backup::expand_home(&req.destination_dir)).map_err(
        |_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                crate::i18n::t("couldn_t_save_the_recovery_kit"),
            )
        },
    )?;

    Ok(Json(RecoveryKitResponse {
        status: "created".to_string(),
    }))
}

pub(crate) async fn ensure_mounted_drive(
    state: &SharedState,
    drive_id: &str,
) -> Result<String, (StatusCode, String)> {
    let guard = state.read().await;
    // Opened only to get files back: the drive needn't be trusted, but its marker must list it.
    if !guard.config.trusted_drives.contains_key(drive_id)
        && guard.config.restore_drives.contains_key(drive_id)
    {
        let mount = guard
            .drive_status
            .mount_path
            .clone()
            .filter(|_| guard.drive_status.connected)
            .ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    crate::i18n::t("plug_in_your_aegis_drive_first"),
                )
            })?;
        let on_drive = read_marker(FsPath::new(&mount))
            .ok()
            .flatten()
            .is_some_and(|m| m.instances.iter().any(|i| i == drive_id));
        if !on_drive {
            return Err((
                StatusCode::BAD_REQUEST,
                crate::i18n::t("a_different_drive_is_plugged_i"),
            ));
        }
        return Ok(mount);
    }
    if !guard.drive_status.connected || !guard.drive_status.trusted {
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("plug_in_your_aegis_drive_first"),
        ));
    }
    if !guard.drive_status.has_instance(drive_id) {
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("a_different_drive_is_plugged_i"),
        ));
    }
    guard.drive_status.mount_path.clone().ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            crate::i18n::t("the_drive_isn_t_ready_yet_wait"),
        )
    })
}

/// User-facing error for a failed restic call: wrong passphrase is surfaced, rest gets `fallback`.
pub(crate) fn restic_err(err: anyhow::Error, fallback: &str) -> (StatusCode, String) {
    error!("restic call failed: {:#}", err);
    let msg = err.to_string();
    if msg == crate::restic::WRONG_PASSPHRASE {
        (StatusCode::BAD_REQUEST, crate::i18n::t("wrong_passphrase"))
    } else {
        (StatusCode::INTERNAL_SERVER_ERROR, fallback.to_string())
    }
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn folder_size_takes_only_folders() {
        use super::*;
        let ask = |path: &str| {
            folder_size(Json(FolderSizeRequest {
                path: path.to_string(),
            }))
        };
        let dir = std::env::temp_dir().join(format!("aegis-folder-size-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("f"), "abc").unwrap();
        let ok = ask(dir.to_str().unwrap()).await;
        let file = ask(dir.join("f").to_str().unwrap()).await;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(ok.unwrap().0.bytes, 3);
        assert_eq!(file.unwrap_err().0, StatusCode::BAD_REQUEST);
        assert_eq!(
            ask("Documents").await.unwrap_err().0,
            StatusCode::BAD_REQUEST
        );
    }

    pub(super) fn two_backups() -> crate::config::AgentConfig {
        let mut config = crate::config::AgentConfig::default();
        for id in ["d1", "d2"] {
            let drive = serde_json::from_value(serde_json::json!({
                "drive_id": id, "label": id, "repository_path": ".aegis/repo",
                "repository_id": null, "last_seen_epoch": null
            }))
            .unwrap();
            config.trusted_drives.insert(id.to_string(), drive);
        }
        config
    }

    #[test]
    fn config_update_keeps_fields_it_does_not_send() {
        let mut config = two_backups();
        config.language = Some("sv".into());
        let req: super::ConfigUpdateRequest =
            serde_json::from_value(serde_json::json!({"paranoid_mode": true})).unwrap();
        req.apply(&mut config);
        assert_eq!(config.language.as_deref(), Some("sv"));
        let req: super::ConfigUpdateRequest =
            serde_json::from_value(serde_json::json!({"update_policy": "off"})).unwrap();
        req.apply(&mut config);
        assert_eq!(config.update_policy, crate::config::UpdatePolicy::Off);
        assert!(
            config.paranoid_mode
                && config
                    .trusted_drives
                    .values()
                    .all(|d| !d.options.remember_passphrase),
            "invariants still enforced"
        );
    }

    #[tokio::test]
    async fn beta_updates_change_alone_and_show_in_status() {
        use super::*;
        let state: SharedState = std::sync::Arc::new(tokio::sync::RwLock::new(
            crate::state::AgentRuntimeState::new(AgentConfig::default(), None),
        ));
        let shown = |status: StatusResponse| {
            let config = serde_json::to_value(status).unwrap()["config"].clone();
            serde_json::json!([config["beta_updates"], config["update_policy"]])
        };
        let post = |body: serde_json::Value| {
            update_config(
                State(state.clone()),
                Json(serde_json::from_value(body).unwrap()),
            )
        };

        let status = get_status(State(state.clone())).await.0;
        assert_eq!(shown(status), serde_json::json!([false, "security"]));
        let status = post(serde_json::json!({"beta_updates": true})).await;
        assert_eq!(
            shown(status.unwrap().0),
            serde_json::json!([true, "security"])
        );
        let status = post(serde_json::json!({"update_policy": "all"})).await;
        assert_eq!(shown(status.unwrap().0), serde_json::json!([true, "all"]));
        let status = post(serde_json::json!({"beta_updates": false})).await;
        assert_eq!(shown(status.unwrap().0), serde_json::json!([false, "all"]));
        assert_eq!(state.read().await.config.beta_updates, Some(false));
    }

    #[test]
    fn options_change_only_their_backup() {
        let mut config = two_backups();
        let update: super::OptionsUpdate = serde_json::from_value(serde_json::json!({
            "exclude_patterns": ["*.iso"], "reminder_days": 2
        }))
        .unwrap();
        assert!(!super::apply_options(&mut config, "d1", update));
        let d1 = &config.trusted_drives["d1"].options;
        assert_eq!(d1.exclude_patterns, vec!["*.iso".to_string()]);
        assert_eq!(d1.reminder_days, 2);
        assert!(d1.quick_verify, "fields not sent are kept");
        assert_eq!(
            config.trusted_drives["d2"].options,
            crate::config::BackupOptions::default()
        );
    }

    #[test]
    fn remember_off_forgets_only_that_backups_passphrase() {
        let mut config = two_backups();
        let off = || serde_json::from_value(serde_json::json!({"remember_passphrase": false}));
        assert!(super::apply_options(&mut config, "d1", off().unwrap()));
        assert!(!config.trusted_drives["d1"].options.remember_passphrase);
        assert!(config.trusted_drives["d2"].options.remember_passphrase);
        assert!(!super::apply_options(
            &mut config,
            "missing",
            off().unwrap()
        ));
    }
    #[tokio::test]
    async fn update_hold_waits_for_backups_and_blocks_new_ones() {
        use super::*;
        let state: SharedState = std::sync::Arc::new(tokio::sync::RwLock::new(
            crate::state::AgentRuntimeState::new(AgentConfig::default(), None),
        ));
        let hold =
            |h: bool| maintenance(State(state.clone()), Json(MaintenanceRequest { hold: h }));

        state.write().await.running_drive_ids.insert("d1".into());
        assert_eq!(hold(true).await.unwrap_err().0, StatusCode::CONFLICT);
        state.write().await.running_drive_ids.clear();

        state.write().await.drive_setups = 1;
        assert!(hold(true).await.is_err(), "drive setup in progress");
        state.write().await.drive_setups = 0;

        // A connected, set-up drive, so start_backup gets as far as the hold check.
        {
            let mut g = state.write().await;
            let drive: TrustedDrive = serde_json::from_value(serde_json::json!({
                "drive_id": "p1", "label": "D", "repository_path": ".aegis/repo",
                "repository_id": null, "last_seen_epoch": null
            }))
            .unwrap();
            g.config.trusted_drives.insert("d1".into(), drive);
            g.drive_status.connected = true;
            g.drive_status.trusted = true;
            g.drive_status.instance_ids = vec!["d1".into()];
            g.drive_status.mount_path = Some(std::env::temp_dir().to_string_lossy().into());
        }
        assert!(hold(true).await.is_ok());
        let backup = start_backup(
            State(state.clone()),
            Json(BackupRequest {
                drive_id: "d1".into(),
                passphrase: Some("x".into()),
            }),
        )
        .await;
        assert_eq!(backup.unwrap_err(), updating());
        assert!(state.read().await.running_drive_ids.is_empty());
        assert!(hold(false).await.is_ok());
        assert!(!state.read().await.update_hold);
    }

    #[tokio::test]
    async fn restore_only_backup_restores_but_never_backs_up() {
        use super::*;
        let root = std::env::temp_dir().join(format!("aegis-ro-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let mut marker = crate::drive::DriveMarker::new(None);
        marker.instances = vec!["a1".into()];
        crate::drive::write_marker(&root, &marker).unwrap();

        let state: SharedState = std::sync::Arc::new(tokio::sync::RwLock::new(
            crate::state::AgentRuntimeState::new(AgentConfig::default(), None),
        ));
        {
            let mut g = state.write().await;
            let drive: TrustedDrive = serde_json::from_value(serde_json::json!({
                "drive_id": marker.drive_id, "label": null, "repository_path": ".aegis/repo",
                "repository_id": null, "last_seen_epoch": null
            }))
            .unwrap();
            g.config.restore_drives.insert("a1".into(), drive);
            // The drive holds no backup of this computer, so it isn't trusted.
            g.drive_status.connected = true;
            g.drive_status.mount_path = Some(root.to_string_lossy().into());
        }

        let mount = ensure_mounted_drive(&state, "a1").await.unwrap();
        assert_eq!(mount, root.to_string_lossy());
        assert!(state.read().await.config.restorable("a1").is_some());

        let backup = start_backup(
            State(state.clone()),
            Json(BackupRequest {
                drive_id: "a1".into(),
                passphrase: Some("x".into()),
            }),
        )
        .await;
        assert_eq!(backup.unwrap_err().0, StatusCode::BAD_REQUEST);
        assert!(state.read().await.running_drive_ids.is_empty());
        let status = get_status(State(state.clone())).await.0;
        assert!(status.trusted_drives.is_empty(), "no card");

        // Another drive in the same slot: its marker doesn't list the backup.
        marker.instances.clear();
        crate::drive::write_marker(&root, &marker).unwrap();
        assert!(ensure_mounted_drive(&state, "a1").await.is_err());
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn ymd_from_days() {
        assert_eq!(super::ymd(0), "1970-01-01");
        assert_eq!(super::ymd(20512), "2026-02-28");
    }

    use super::host_allowed;

    #[test]
    fn host_check_allows_only_loopback() {
        assert!(host_allowed("127.0.0.1:7878"));
        assert!(host_allowed("localhost:7878"));
        assert!(!host_allowed("evil.example:7878"));
        assert!(!host_allowed("127.0.0.1.evil.example"));
        assert!(!host_allowed(""));
    }
}

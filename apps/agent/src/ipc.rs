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

#[derive(Debug, Deserialize)]
struct DiscontinueDriveRequest {
    drive_id: String,
    /// User must type the drive label to confirm, e.g. "backup-abc123"
    confirm_label: String,
    /// If true and the drive is currently connected, unmount and securely wipe it (overwrite with zeros).
    #[serde(default)]
    wipe: bool,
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

/// A new backup starts with today's defaults; one set up again keeps its own, except for
/// the remember choice made in this setup.
fn setup_options(known: Option<&TrustedDrive>, remember: bool) -> BackupOptions {
    let mut options = known.map(|k| k.options.clone()).unwrap_or_default();
    options.remember_passphrase = remember;
    options
}

/// Saves the passphrase of a backup just set up in the keychain, or, set up again with "ask
/// every time", forgets what an earlier setup saved.
fn keep_passphrase(instance_id: &str, passphrase: &str, remember: bool) {
    if remember {
        if let Err(err) = keychain::store_passphrase(instance_id, passphrase) {
            error!("Keychain store failed: {}", Redact::new(err));
        }
    } else {
        let _ = keychain::delete_passphrase(instance_id);
    }
}

#[derive(Debug, Deserialize)]
struct SetupDriveRequest {
    mount_path: String,
    label: Option<String>,
    /// Sources to back up to this drive; if empty/absent, use global default.
    backup_sources: Option<Vec<BackupSource>>,
    passphrase: String,
    remember_passphrase: bool,
    paranoid_mode: bool,
    /// Create a separate backup when the passphrase opens none of the drive's existing ones.
    #[serde(default)]
    new_instance: bool,
    /// Open an existing backup only to get files back: nothing is written to the drive, it gets
    /// no card and is never backed up to (see AgentConfig::restore_drives).
    #[serde(default)]
    restore_only: bool,
}

#[derive(Debug, Serialize)]
struct SetupDriveResponse {
    drive_id: String,
    repository_id: String,
    /// True if the passphrase opened a backup that already existed (e.g. handover to a new computer).
    existing: bool,
    /// For an existing backup: the computers that backed up to it and their folders (newest backup each).
    previous_computers: Vec<PreviousComputer>,
    /// The passphrase opened a backup this computer already uses: the chosen folders were added to it.
    joined: bool,
    /// When joined: names of the folders that were new to that backup (shown to the user).
    added_folders: Vec<String>,
}

#[derive(Debug, Serialize)]
struct PreviousComputer {
    host: String,
    folders: Vec<String>,
    last_backup: String,
}

/// Newest snapshot per computer, newest computer first.
fn previous_computers(snapshots: Vec<crate::restic::SnapshotInfo>) -> Vec<PreviousComputer> {
    let mut latest: Vec<crate::restic::SnapshotInfo> = Vec::new();
    for snap in snapshots {
        let host = snap.hostname.as_deref().unwrap_or_default();
        match latest.iter_mut().find(|s| {
            s.hostname.as_deref().unwrap_or_default() == host || {
                !host.is_empty()
                    && crate::restic::same_host(s.hostname.as_deref().unwrap_or_default(), host)
            }
        }) {
            Some(s) if s.time < snap.time => *s = snap,
            Some(_) => {}
            None => latest.push(snap),
        }
    }
    let mut out: Vec<PreviousComputer> = latest
        .into_iter()
        .map(|s| PreviousComputer {
            host: s.hostname.unwrap_or_default(),
            folders: s.paths,
            last_backup: s.time,
        })
        .collect();
    out.sort_by(|a, b| b.last_backup.cmp(&a.last_backup));
    out
}

/// This computer's (`host`) newest backup in this list, with its time. Another computer's
/// backups don't count: the card is about this computer. A time in the future (wrong clock or a
/// crafted drive) is skipped: kept, it would hold off timed backups and overdue reminders until
/// then.
fn newest_own_snapshot<'a>(
    snapshots: &'a [crate::restic::SnapshotInfo],
    host: &str,
) -> Option<(&'a crate::restic::SnapshotInfo, u64)> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs());
    snapshots
        .iter()
        .filter(|s| {
            s.hostname
                .as_deref()
                .is_some_and(|h| crate::restic::same_host(h, host))
        })
        .filter_map(|s| {
            let (secs, _) = crate::restore_test::parse_time(&s.time)?;
            Some((s, u64::try_from(secs).ok()?))
        })
        .filter(|&(_, secs)| secs <= now)
        .max_by_key(|&(_, secs)| secs)
}

/// When this computer last backed up into this list, so a backup it continues doesn't show
/// "Never".
fn newest_snapshot_epoch(snapshots: &[crate::restic::SnapshotInfo], host: &str) -> Option<u64> {
    newest_own_snapshot(snapshots, host).map(|(_, secs)| secs)
}

/// Folders a continued backup had: those of the same backup its last backup time comes from.
/// Another computer's folders aren't this one's. Folders missing here are left out; None if none
/// are left.
fn continued_folders(
    snapshots: &[crate::restic::SnapshotInfo],
    host: &str,
) -> Option<Vec<BackupSource>> {
    let (snap, _) = newest_own_snapshot(snapshots, host)?;
    // restic lists a snapshot's folders as this system writes them (`C:\Users\x` on Windows),
    // not in the `/C/Users/x` form of its file lists, always absolute. The drive is untrusted:
    // only real folders here count, never a file, a relative path, the whole disk or a device or
    // `\\?\` path. Nor a network share: checking one would connect to a server the drive picked
    // and could hand it the user's Windows sign-in.
    let (here, missing): (Vec<_>, Vec<_>) = snap.paths.iter().partition(|p| {
        let p = FsPath::new(p.as_str());
        let plain_prefix = match p.components().next() {
            Some(std::path::Component::Prefix(pre)) => {
                matches!(pre.kind(), std::path::Prefix::Disk(_))
            }
            _ => true,
        };
        plain_prefix
            && p.is_absolute()
            && p.parent().is_some()
            && !p.components().any(|c| c == std::path::Component::ParentDir)
            && p.is_dir()
    });
    if !missing.is_empty() {
        tracing::info!(
            "setup drive: {} folder(s) of the continued backup are not folders on this computer",
            missing.len()
        );
    }
    let sources: Vec<BackupSource> = here
        .into_iter()
        .map(|p| BackupSource {
            label: FsPath::new(p)
                .file_name()
                .and_then(|n| sanitize_label(&n.to_string_lossy()))
                .unwrap_or_else(|| "Source".to_string()),
            path: p.clone(),
        })
        .collect();
    (!sources.is_empty()).then_some(sources)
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
struct SnapshotsRequest {
    drive_id: String,
    passphrase: Option<String>,
}

#[derive(Debug, Serialize)]
struct SnapshotsResponse {
    snapshots: Vec<crate::restic::SnapshotInfo>,
}

#[derive(Debug, Deserialize)]
struct SnapshotStatsRequest {
    drive_id: String,
    snapshot_id: String,
    /// Count only the files under these folders (browse `entries[].path`); empty: the whole backup.
    #[serde(default)]
    paths: Vec<String>,
    passphrase: Option<String>,
}

#[derive(Debug, Serialize)]
struct SnapshotStatsResponse {
    total_size: u64,
    total_file_count: u64,
}

#[derive(Debug, Deserialize)]
struct BrowseRequest {
    drive_id: String,
    snapshot_id: String,
    /// Snapshot-internal path to list; absent/empty lists the backup's top-level folders.
    path: Option<String>,
    passphrase: Option<String>,
}

#[derive(Debug, Serialize)]
struct BrowseResponse {
    entries: Vec<crate::restic::BrowseEntry>,
}

#[derive(Debug, Deserialize)]
struct RestoreRequest {
    drive_id: String,
    snapshot_id: String,
    /// Folder the user chose; files go straight into it. Absent: a new folder on the Desktop.
    target_path: Option<String>,
    /// Name of the new Desktop folder when `target_path` is absent ("Restored 6 Dec 2026").
    new_folder: Option<String>,
    include_paths: Vec<String>,
    passphrase: Option<String>,
}

#[derive(Debug, Serialize)]
struct RestoreResponse {
    status: String,
    /// Where the files went.
    target_path: String,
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

#[derive(Debug, Deserialize)]
struct EjectRequest {
    mount_path: String,
    /// Also report the result as a desktop notification (eject from the tray menu).
    #[serde(default)]
    notify: bool,
}

#[derive(Debug, Deserialize)]
struct MountRequest {
    devnode: String,
}

#[derive(Debug, Serialize)]
struct MountResponse {
    mount_path: String,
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

#[derive(Debug, Deserialize)]
struct UpdateDriveRequest {
    drive_id: String,
    /// New in-app name (sanitized; duplicate check excluding this drive).
    label: Option<String>,
    /// New backup sources for this drive only; if absent, leave unchanged.
    backup_sources: Option<Vec<BackupSource>>,
    /// Options to change for this backup only; fields left out are kept.
    #[serde(default)]
    options: Option<OptionsUpdate>,
}

#[derive(Debug, Deserialize)]
struct FormatRequest {
    devnode: String,
    /// Ignored: disk volume label is always aegis-xxxxxxxx; in-app name is stored in the marker on the drive.
    #[allow(dead_code)]
    label: Option<String>,
}

#[derive(Debug, Serialize)]
struct FormatResponse {
    status: String,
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

async fn setup_drive(
    State(state): State<SharedState>,
    Json(req): Json<SetupDriveRequest>,
) -> Result<Json<SetupDriveResponse>, (StatusCode, String)> {
    debug!(
        "setup drive: request mount_path={} label_set={} backup_sources_count={}",
        req.mount_path,
        req.label.is_some(),
        req.backup_sources.as_ref().map(|v| v.len()).unwrap_or(0)
    );
    // Setup writes to the drive (marker, new repo): counts as busy so an update waits for it.
    let _busy = {
        let mut guard = state.write().await;
        if guard.update_hold {
            return Err(updating());
        }
        guard.drive_setups += 1;
        BusyGuard(state.clone())
    };
    let mount_path = PathBuf::from(&req.mount_path);
    if !mount_path.exists() {
        tracing::warn!(
            "setup drive: mount path does not exist path={}",
            req.mount_path
        );
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("drive_not_found_unplug_it_and"),
        ));
    }
    if resolve_device_for_mount(&mount_path).is_none() && !devices::is_setup_candidate(&mount_path)
    {
        tracing::warn!(
            "setup drive: mount path is not a mounted drive path={}",
            req.mount_path
        );
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("that_location_isn_t_a_usb_driv"),
        ));
    }
    if req.passphrase.trim().is_empty() {
        tracing::warn!("setup drive: empty passphrase");
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("enter_your_passphrase"),
        ));
    }

    let (final_label, backup_sources) = {
        let guard = state.read().await;
        let config = &guard.config;
        let raw_label = req
            .label
            .as_ref()
            .and_then(|s| {
                let t = s.trim();
                if t.is_empty() {
                    None
                } else {
                    Some(t.to_string())
                }
            })
            .unwrap_or_else(|| default_drive_label(config));
        let final_label = sanitize_label(&raw_label)
            .or_else(|| sanitize_label(&default_drive_label(config)))
            .unwrap_or_else(|| "backup".to_string());
        let sources = req
            .backup_sources
            .clone()
            .filter(|v| !v.is_empty())
            .map(|vec| {
                vec.into_iter()
                    .map(|s| BackupSource {
                        label: sanitize_label(&s.label).unwrap_or_else(|| "Source".to_string()),
                        path: s.path,
                    })
                    .collect::<Vec<_>>()
            });
        (final_label, sources)
    };

    let restic = {
        let guard = state.read().await;
        Restic::resolve(guard.config.restic_path.as_deref()).map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                crate::i18n::t("backup_engine_missing_please_r"),
            )
        })?
    };

    let internal = |what: &str, e: anyhow::Error| {
        tracing::error!("setup drive: {} failed error={}", what, e);
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::tr("couldnt_prepare_drive", &[("what", what)]),
        )
    };

    let no_backup_opened = || {
        (
            StatusCode::CONFLICT,
            "This passphrase doesn't open any backup on this drive. Check it and try again, \
             or create a separate new backup on this drive."
                .to_string(),
        )
    };
    if req.restore_only && req.new_instance {
        return Err((
            StatusCode::BAD_REQUEST,
            "restore_only and new_instance exclude each other".to_string(),
        ));
    }

    debug!("setup drive: reading marker");
    let marker = match read_marker(&mount_path).map_err(|e| internal("read", e))? {
        Some(marker) => marker,
        None if req.restore_only => return Err(no_backup_opened()),
        None => {
            let marker = DriveMarker::new(Some(final_label.clone()));
            write_marker(&mount_path, &marker).map_err(|e| internal("write", e))?;
            marker
        }
    };
    ensure_writable_format(&marker).map_err(|e| (StatusCode::BAD_REQUEST, e.to_string()))?;
    // A typed name used by a backup on another drive: refuse before creating anything here.
    if let Some(typed) = req.label.as_deref().and_then(sanitize_label) {
        let clash = state
            .read()
            .await
            .config
            .trusted_drives
            .iter()
            .any(|(id, d)| {
                !marker.instances.contains(id)
                    && d.label.as_deref().map(str::trim).map(str::to_lowercase)
                        == Some(typed.trim().to_lowercase())
            });
        if clash {
            return Err((
                StatusCode::BAD_REQUEST,
                crate::i18n::t("another_backup_already_uses_th"),
            ));
        }
    }

    // Find the instance this passphrase opens; restic itself checks the passphrase.
    let mut found = None;
    for id in &marker.instances {
        let Ok(meta) = read_instance(&mount_path, id) else {
            continue;
        };
        let repo = mount_path.join(&meta.repo_path);
        if !repo.join("config").exists() {
            continue;
        }
        match restic.repository_id(&repo, &req.passphrase).await {
            Ok(repo_id) => {
                found = Some((meta, repo_id));
                break;
            }
            Err(e) => debug!("setup drive: instance {} not opened: {}", id, e),
        }
    }

    if req.restore_only {
        let (meta, repo_id) = found.ok_or_else(no_backup_opened)?;
        let drive_id =
            crate::restore_only::open(&state, &mount_path, &marker, meta, &repo_id).await;
        return Ok(Json(SetupDriveResponse {
            drive_id,
            repository_id: repo_id,
            existing: true,
            previous_computers: Vec::new(),
            joined: false,
            added_folders: Vec::new(),
        }));
    }

    let existing = found.is_some();
    let (meta, repo_id) = match found {
        Some(hit) => hit,
        None if marker.instances.is_empty() || req.new_instance => {
            debug!("setup drive: creating new instance");
            let (meta, repo) = create_instance(&mount_path).map_err(|e| internal("create", e))?;
            let repo_id = restic
                .init_repo(&repo, &req.passphrase)
                .await
                .map_err(|e| internal("initialize", e))?;
            register_instance(&mount_path, &meta.instance_id)
                .map_err(|e| internal("register", e))?;
            (meta, repo_id)
        }
        None => return Err(no_backup_opened()),
    };
    let instance_id = meta.instance_id.clone();

    // Setting up a backup this computer already knows (e.g. after reinstalling the drive list)
    // keeps its name and history unless a new name was typed.
    let known = {
        state
            .read()
            .await
            .config
            .trusted_drives
            .get(&instance_id)
            .cloned()
    };
    // Same passphrase as a backup this computer already uses: the two join. It keeps its name,
    // and the chosen folders are added to its own (renaming is what Rename is for).
    let joined = known.is_some();
    let typed_label = req
        .label
        .as_deref()
        .and_then(sanitize_label)
        .filter(|l| !l.trim().is_empty());
    let final_label = match (&known, typed_label) {
        (Some(k), _) => k.label.clone().unwrap_or(final_label),
        (None, Some(typed)) => typed,
        (None, None) => final_label,
    };
    if state
        .read()
        .await
        .config
        .label_exists(&final_label, Some(&instance_id))
    {
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("another_backup_already_uses_th"),
        ));
    }

    let snapshots = if existing {
        let repo = mount_path.join(&meta.repo_path);
        restic
            .snapshots(&repo, &req.passphrase)
            .await
            .unwrap_or_default()
    } else {
        Vec::new()
    };
    let previous = previous_computers(snapshots.clone());

    let mut added_folders = Vec::new();
    let mut guard = state.write().await;
    guard.config.paranoid_mode = req.paranoid_mode;
    let options = setup_options(known.as_ref(), req.remember_passphrase);

    let trusted = TrustedDrive {
        drive_id: marker.drive_id.clone(),
        label: Some(final_label.clone()),
        repository_path: meta.repo_path,
        repository_id: Some(repo_id.clone()),
        last_seen_epoch: known.as_ref().and_then(|k| k.last_seen_epoch),
        // A backup continued here shows when this computer last backed up into it.
        last_backup_epoch: known
            .as_ref()
            .and_then(|k| k.last_backup_epoch)
            .or_else(|| newest_snapshot_epoch(&snapshots, &restic.host)),
        last_backup_snapshot_id: known
            .as_ref()
            .and_then(|k| k.last_backup_snapshot_id.clone()),
        backup_sources: match (&known, backup_sources) {
            (Some(_), Some(new)) => {
                let mut all = guard.config.backup_sources_for_drive(&instance_id);
                for s in new {
                    if !all.iter().any(|a| a.path == s.path) {
                        added_folders.push(display_label(&s));
                        all.push(s);
                    }
                }
                Some(all)
            }
            (Some(k), None) => k.backup_sources.clone(),
            // Continued after this computer forgot it: keep the folders it was backing up.
            (None, new) => new.or_else(|| continued_folders(&snapshots, &restic.host)),
        },
        file_counts: known
            .as_ref()
            .map(|k| k.file_counts.clone())
            .unwrap_or_default(),
        restore_test: known.as_ref().and_then(|k| k.restore_test),
        options,
        recovery_key_id: known.as_ref().and_then(|k| k.recovery_key_id.clone()),
        extra: known.map(|k| k.extra).unwrap_or_default(),
    };
    guard
        .config
        .trusted_drives
        .insert(instance_id.clone(), trusted);
    guard.config.enforce_security_invariants();
    guard.config.restore_drives.remove(&instance_id);
    guard.config.save().map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("couldn_t_save_settings_check_f"),
        )
    })?;

    // Mark the drive we just set up as connected and trusted so the dashboard shows it immediately.
    let mount_str = mount_path.to_string_lossy().to_string();
    guard.drive_status.connected = true;
    guard.drive_status.trusted = true;
    guard.drive_status.drive_id = Some(instance_id.clone());
    if !guard.drive_status.instance_ids.contains(&instance_id) {
        guard.drive_status.instance_ids.push(instance_id.clone());
    }
    guard.drive_status.label = Some(final_label);
    guard.drive_status.unknown_backups = crate::usb::unknown_backups(&guard.config, &marker);
    guard.drive_status.mount_path = Some(mount_str.clone());
    if let Some(device) = crate::usb::resolve_device_for_mount(&mount_path) {
        guard.drive_status.devnode = Some(device.to_string_lossy().to_string());
    }

    keep_passphrase(
        &instance_id,
        &req.passphrase,
        guard.config.trusted_drives[&instance_id]
            .options
            .remember_passphrase,
    );

    drop(guard);
    tracing::info!(
        "setup drive: success drive_id={} instance_id={} repository_id={}",
        marker.drive_id,
        instance_id,
        repo_id
    );
    Ok(Json(SetupDriveResponse {
        drive_id: instance_id,
        repository_id: repo_id,
        existing,
        previous_computers: previous,
        joined,
        added_folders,
    }))
}

/// Deletes one backup from the plugged-in drive (its files too); other backups on the drive stay.
async fn delete_backup(
    State(state): State<SharedState>,
    Json(req): Json<DiscontinueDriveRequest>,
) -> Result<Json<StatusResponse>, (StatusCode, String)> {
    let bad = |msg: &str| (StatusCode::BAD_REQUEST, msg.to_string());
    let mount = {
        let mut guard = state.write().await;
        let drive = guard
            .config
            .trusted_drives
            .get(&req.drive_id)
            .ok_or((StatusCode::NOT_FOUND, crate::i18n::t("backup_not_found")))?;
        let expected = drive.label.as_deref().unwrap_or("");
        if expected.is_empty() || req.confirm_label.trim() != expected {
            return Err(bad(&crate::i18n::t("that_name_doesn_t_match_type_t")));
        }
        if guard.running_drive_ids.contains(&req.drive_id)
            || guard.restore_drive_id.as_deref() == Some(req.drive_id.as_str())
        {
            return Err(bad(&crate::i18n::t("wait_until_this_backup_s_backu")));
        }
        let mount = match &guard.drive_status.mount_path {
            Some(m) if guard.drive_status.has_instance(&req.drive_id) => m.clone(),
            _ => return Err(bad(&crate::i18n::t("plug_in_the_drive_with_this_ba"))),
        };
        // Blocks backups of this backup while its files are deleted.
        guard.running_drive_ids.insert(req.drive_id.clone());
        mount
    };
    let id = req.drive_id.clone();
    let deleted = tokio::task::spawn_blocking(move || {
        crate::drive::delete_instance(FsPath::new(&mount), &id)
    })
    .await;
    let mut guard = state.write().await;
    guard.running_drive_ids.remove(&req.drive_id);
    if !matches!(deleted, Ok(Ok(()))) {
        tracing::error!("delete backup failed drive_id={}", req.drive_id);
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("couldn_t_delete_the_backup_fro"),
        ));
    }
    guard.config.trusted_drives.remove(&req.drive_id);
    guard
        .drive_status
        .instance_ids
        .retain(|i| i != &req.drive_id);
    guard.drive_status.trusted = !guard.drive_status.instance_ids.is_empty();
    if guard.drive_status.drive_id.as_deref() == Some(req.drive_id.as_str()) {
        guard.drive_status.drive_id = guard.drive_status.instance_ids.first().cloned();
    }
    let _ = guard.config.save();
    drop(guard);
    let _ = keychain::delete_passphrase(&req.drive_id);
    tracing::info!("delete backup: done drive_id={}", req.drive_id);
    Ok(get_status(State(state)).await)
}

async fn discontinue_drive(
    State(state): State<SharedState>,
    Json(req): Json<DiscontinueDriveRequest>,
) -> Result<Json<StatusResponse>, (StatusCode, String)> {
    debug!(
        "discontinue drive: request drive_id={} wipe={}",
        req.drive_id, req.wipe
    );
    let mut guard = state.write().await;
    // A backup opened only to get files back has no name to type and nothing saved here:
    // forgetting it closes it, and the drive offers Get files back again.
    if crate::restore_only::forget_one(&mut guard, &req.drive_id) {
        let marker = guard
            .drive_status
            .mount_path
            .as_ref()
            .and_then(|m| read_marker(FsPath::new(m)).ok().flatten());
        if let Some(marker) = marker {
            guard.drive_status.unknown_backups =
                crate::usb::unknown_backups(&guard.config, &marker);
        }
        drop(guard);
        return Ok(get_status(State(state)).await);
    }
    let drive = guard
        .config
        .trusted_drives
        .get(&req.drive_id)
        .ok_or_else(|| {
            tracing::warn!(
                "discontinue drive: drive not found drive_id={}",
                req.drive_id
            );
            (StatusCode::NOT_FOUND, crate::i18n::t("drive_not_found"))
        })?;
    let expected = drive.label.as_deref().unwrap_or("");
    if expected.is_empty() {
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("this_backup_has_no_name_so_it"),
        ));
    }
    let confirmed = req.confirm_label.trim();
    if confirmed != expected {
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("that_name_doesn_t_match_type_t"),
        ));
    }
    let drive_id = req.drive_id.clone();
    let devnode_to_wipe: Option<String> = if req.wipe {
        if !guard.drive_status.has_instance(&drive_id) || guard.drive_status.devnode.is_none() {
            return Err((
                StatusCode::BAD_REQUEST,
                crate::i18n::t("plug_in_the_drive_to_erase_it"),
            ));
        }
        let others = guard
            .drive_status
            .mount_path
            .as_ref()
            .and_then(|m| read_marker(FsPath::new(m)).ok().flatten())
            .is_some_and(|m| m.instances.iter().any(|i| i != &drive_id));
        if others {
            return Err((
                StatusCode::BAD_REQUEST,
                "This drive also holds other backups, so it can't be erased. \
                 Forget it without erasing instead."
                    .to_string(),
            ));
        }
        guard.drive_status.devnode.clone()
    } else {
        None
    };
    // Erase first: if that fails, the drive stays on the list and the user can try again.
    if let Some(devnode) = devnode_to_wipe {
        drop(guard);
        if let Err(e) = devices::unmount_partition(&devnode) {
            tracing::warn!("discontinue wipe: unmount failed: {}", e);
        }
        if let Err(e) = devices::secure_wipe_block_device(&devnode) {
            tracing::error!("discontinue wipe failed: {}", e);
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                "Couldn't erase the drive, so it wasn't forgotten. Unplug it, plug it back in, \
                 and try again, or forget it without erasing."
                    .to_string(),
            ));
        }
        guard = state.write().await;
        guard.drive_status.connected = false;
        guard.drive_status.clear_drive();
        guard.drive_status.mount_path = None;
        guard.drive_status.devnode = None;
    }
    guard.config.trusted_drives.remove(&drive_id);
    guard.drive_status.instance_ids.retain(|i| i != &drive_id);
    guard.drive_status.trusted = !guard.drive_status.instance_ids.is_empty();
    if guard.drive_status.drive_id.as_deref() == Some(drive_id.as_str()) {
        guard.drive_status.drive_id = guard.drive_status.instance_ids.first().cloned();
    }
    guard.config.save().map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("couldn_t_save_settings_check_f"),
        )
    })?;
    drop(guard);
    let _ = keychain::delete_passphrase(&drive_id);
    Ok(get_status(State(state)).await)
}

async fn update_drive(
    State(state): State<SharedState>,
    Json(req): Json<UpdateDriveRequest>,
) -> Result<Json<StatusResponse>, (StatusCode, String)> {
    debug!(
        "update drive: drive_id={} label_set={} backup_sources_set={} options_set={}",
        req.drive_id,
        req.label.is_some(),
        req.backup_sources.is_some(),
        req.options.is_some()
    );
    let mut guard = state.write().await;
    if !guard.config.trusted_drives.contains_key(&req.drive_id) {
        drop(guard);
        return Err((StatusCode::NOT_FOUND, crate::i18n::t("drive_not_found")));
    }

    if let Some(raw_label) = &req.label {
        let new_label = sanitize_label(raw_label)
            .or_else(|| sanitize_label(raw_label.trim()))
            .filter(|s| !s.is_empty())
            .ok_or_else(|| {
                (
                    StatusCode::BAD_REQUEST,
                    crate::i18n::t("please_enter_a_name_using_lett"),
                )
            })?;
        if guard.config.label_exists(&new_label, Some(&req.drive_id)) {
            return Err((
                StatusCode::BAD_REQUEST,
                crate::i18n::t("another_backup_already_uses_th"),
            ));
        }
        if let Some(drive) = guard.config.trusted_drives.get_mut(&req.drive_id) {
            drive.label = Some(new_label.clone());
        }
        if guard.drive_status.has_instance(&req.drive_id) {
            if guard.drive_status.drive_id.as_deref() == Some(req.drive_id.as_str()) {
                guard.drive_status.label = Some(new_label.clone());
            }
            if let Some(ref mount_path_str) = guard.drive_status.mount_path {
                let mount_path = PathBuf::from(mount_path_str.clone());
                drop(guard);
                // The drive's own name is public; only rename it if it holds a single backup.
                if let Ok(Some(mut marker)) =
                    read_marker(&mount_path).map(|m| m.filter(|m| m.instances.len() <= 1))
                {
                    marker.label = Some(new_label);
                    let _ = write_marker(&mount_path, &marker);
                }
                guard = state.write().await;
            }
        }
    }

    if let Some(update) = req.options {
        if apply_options(&mut guard.config, &req.drive_id, update) {
            let _ = keychain::delete_passphrase(&req.drive_id);
        }
    }

    if let Some(sources) = &req.backup_sources {
        let sanitized: Vec<BackupSource> = sources
            .iter()
            .map(|s| BackupSource {
                label: sanitize_label(&s.label).unwrap_or_else(|| "Source".to_string()),
                path: s.path.clone(),
            })
            .collect();
        if let Some(drive) = guard.config.trusted_drives.get_mut(&req.drive_id) {
            drive.backup_sources = Some(sanitized);
        }
    }

    guard.config.save().map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("couldn_t_save_settings_check_f"),
        )
    })?;
    drop(guard);
    Ok(get_status(State(state)).await)
}

async fn mount_drive(
    State(_state): State<SharedState>,
    Json(req): Json<MountRequest>,
) -> Result<Json<MountResponse>, (StatusCode, String)> {
    debug!("mount drive: request devnode={}", req.devnode);
    let mount_path = devices::mount_partition(&req.devnode).map_err(|err| {
        let msg = err.to_string();
        tracing::error!("mount drive failed devnode={} error={}", req.devnode, msg);
        if msg.to_lowercase().contains("not authorized")
            || msg.to_lowercase().contains("authentication")
        {
            return (StatusCode::FORBIDDEN, "authorization required".to_string());
        }
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("couldn_t_open_the_drive_unplug"),
        )
    })?;
    tracing::info!(
        "mount drive: success devnode={} mount_path={}",
        req.devnode,
        mount_path
    );
    Ok(Json(MountResponse { mount_path }))
}

async fn format_drive(
    State(state): State<SharedState>,
    Json(req): Json<FormatRequest>,
) -> Result<Json<FormatResponse>, (StatusCode, String)> {
    debug!("format drive: request devnode={}", req.devnode);
    // Backups on the drive before erasing: forgotten afterwards, or they'd stay listed with no files.
    let dev = FsPath::new(&req.devnode);
    let root = crate::usb::find_mount_for_device(dev).unwrap_or_else(|| dev.to_path_buf());
    let erased = read_marker(&root)
        .ok()
        .flatten()
        .map(|m| m.instances)
        .unwrap_or_default();
    devices::format_partition_exfat(&req.devnode).map_err(|err| {
        let msg = err.to_string();
        tracing::error!("format drive failed devnode={} error={}", req.devnode, msg);
        if msg.to_lowercase().contains("not authorized")
            || msg.to_lowercase().contains("authentication")
        {
            return (StatusCode::FORBIDDEN, "authorization required".to_string());
        }
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            "Couldn't erase the drive. Unplug it, plug it back in, and try again. If it still \
             fails, erase it with your computer's disk tool and choose \"exFAT\"."
                .to_string(),
        )
    })?;
    tracing::info!("format drive: success devnode={}", req.devnode);
    if !erased.is_empty() {
        let mut guard = state.write().await;
        for id in &erased {
            guard.config.trusted_drives.remove(id);
            guard.config.restore_drives.remove(id);
            let _ = keychain::delete_passphrase(id);
        }
        guard.drive_status.clear_drive();
        let _ = guard.config.save();
    }
    Ok(Json(FormatResponse {
        status: "ok".to_string(),
    }))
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

#[derive(Debug, Serialize)]
struct RestoreTestResponse {
    /// None: nothing was compared; `skipped` says why.
    result: Option<RestoreTest>,
    /// "no_files" (the backup holds none), "changed" (every original changed since the
    /// backup) or "stopped" (unplugged or stopped).
    #[serde(skip_serializing_if = "Option::is_none")]
    skipped: Option<&'static str>,
}

/// "Check that restore works" (restore_test.rs); answers when the check is done.
async fn test_restore(
    State(state): State<SharedState>,
    Json(req): Json<BackupRequest>,
) -> Result<Json<RestoreTestResponse>, (StatusCode, String)> {
    let config = { state.read().await.config.clone() };
    if config.restorable(&req.drive_id).is_none() {
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("this_drive_isn_t_set_up_in_aeg"),
        ));
    }
    let mount = PathBuf::from(ensure_mounted_drive(&state, &req.drive_id).await?);
    let typed = req.passphrase.clone();
    let passphrase = resolve_passphrase(&config, &req.drive_id, req.passphrase)?;
    {
        let mut guard = state.write().await;
        if guard.update_hold {
            return Err(updating());
        }
        if guard.backup_in_use(&req.drive_id) {
            return Err(in_use());
        }
        guard
            .restore_tests
            .insert(req.drive_id.clone(), CancellationToken::new());
    }
    // In its own task, so the check still cleans up if the app stops waiting.
    let check = tokio::spawn(crate::restore_test::run(
        state.clone(),
        req.drive_id.clone(),
        mount,
        passphrase,
        None,
    ));
    let checked = match check.await {
        Ok(Ok(checked)) => checked,
        Ok(Err(err)) if err.downcast_ref::<LocalProblem>().is_some() => {
            error!("restore check: {}", Redact::new(err));
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                crate::i18n::t("restore_check_local"),
            ));
        }
        Ok(Err(err)) => {
            forget_if_stale(&req.drive_id, typed.is_some(), &err);
            return Err(restic_err(
                err,
                &crate::i18n::t("could_not_read_backups_from_th"),
            ));
        }
        Err(_) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                crate::i18n::t("could_not_read_backups_from_th"),
            ))
        }
    };
    let (result, skipped) = match checked {
        Checked::Done(result) => (Some(result), None),
        Checked::NoFiles => (None, Some("no_files")),
        Checked::Changed => (None, Some("changed")),
        Checked::Stopped => (None, Some("stopped")),
    };
    // A stopped check may end before restic opened the backup: the passphrase is unproven.
    if skipped != Some("stopped") {
        remember_typed(&state, &req.drive_id, typed).await;
    }
    Ok(Json(RestoreTestResponse { result, skipped }))
}

fn being_checked() -> (StatusCode, String) {
    (
        StatusCode::CONFLICT,
        crate::i18n::t("wait_until_the_check_finishes"),
    )
}

pub(crate) fn in_use() -> (StatusCode, String) {
    (
        StatusCode::CONFLICT,
        crate::i18n::t("wait_until_this_backup_s_backu"),
    )
}

#[derive(Debug, Serialize)]
struct ThoroughCheckResponse {
    /// "ok", "problem" (some of the backup can't be read back) or "stopped" (unplugged).
    outcome: &'static str,
}

/// Reads every file of one backup now. Refused while that backup backs up, restores or is
/// checked. Nothing is stored: the answer is the result.
async fn check_thoroughly(
    State(state): State<SharedState>,
    Json(req): Json<BackupRequest>,
) -> Result<Json<ThoroughCheckResponse>, (StatusCode, String)> {
    let config = {
        let guard = state.read().await;
        if guard.backup_in_use(&req.drive_id) {
            return Err(in_use());
        }
        guard.config.clone()
    };
    if !config.trusted_drives.contains_key(&req.drive_id) {
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("this_drive_isn_t_set_up_in_aeg"),
        ));
    }
    let mount = PathBuf::from(ensure_mounted_drive(&state, &req.drive_id).await?);
    let typed = req.passphrase.clone();
    let passphrase = resolve_passphrase(&config, &req.drive_id, req.passphrase)?;
    {
        let mut guard = state.write().await;
        if guard.update_hold {
            return Err(updating());
        }
        if guard.backup_in_use(&req.drive_id) {
            return Err(in_use());
        }
        guard
            .thorough_checks
            .insert(req.drive_id.clone(), CancellationToken::new());
    }
    // In its own task, so the check still cleans up if the app stops waiting.
    let check = tokio::spawn(crate::verify::thorough(
        state.clone(),
        req.drive_id.clone(),
        mount,
        passphrase,
    ));
    let outcome = match check.await {
        Ok(Ok(Some(true))) => "ok",
        Ok(Ok(Some(false))) => "problem",
        Ok(Ok(None)) => "stopped",
        Ok(Err(err)) => {
            forget_if_stale(&req.drive_id, typed.is_some(), &err);
            return Err(restic_err(
                err,
                &crate::i18n::t("could_not_read_backups_from_th"),
            ));
        }
        Err(_) => {
            return Err((
                StatusCode::INTERNAL_SERVER_ERROR,
                crate::i18n::t("could_not_read_backups_from_th"),
            ))
        }
    };
    // A stopped check may end before restic opened the backup: the passphrase is unproven.
    if outcome != "stopped" {
        remember_typed(&state, &req.drive_id, typed).await;
    }
    Ok(Json(ThoroughCheckResponse { outcome }))
}

async fn list_snapshots(
    State(state): State<SharedState>,
    Json(req): Json<SnapshotsRequest>,
) -> Result<Json<SnapshotsResponse>, (StatusCode, String)> {
    let config = { state.read().await.config.clone() };
    let drive = config
        .restorable(&req.drive_id)
        .ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                crate::i18n::t("this_drive_isn_t_set_up_in_aeg"),
            )
        })?
        .clone();

    let mount_path = ensure_mounted_drive(&state, &req.drive_id).await?;
    let typed = req.passphrase.clone();
    let passphrase = resolve_passphrase(&config, &req.drive_id, req.passphrase)?;

    let restic = Restic::resolve(config.restic_path.as_deref()).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("backup_engine_missing_please_r"),
        )
    })?;
    let repo_path = PathBuf::from(mount_path).join(&drive.repository_path);
    let snapshots = restic
        .snapshots(&repo_path, &passphrase)
        .await
        .map_err(|e| {
            forget_if_stale(&req.drive_id, typed.is_some(), &e);
            restic_err(e, &crate::i18n::t("could_not_read_backups_from_th"))
        })?;
    remember_typed(&state, &req.drive_id, typed).await;
    Ok(Json(SnapshotsResponse { snapshots }))
}

async fn snapshot_stats(
    State(state): State<SharedState>,
    Json(req): Json<SnapshotStatsRequest>,
) -> Result<Json<SnapshotStatsResponse>, (StatusCode, String)> {
    let config = { state.read().await.config.clone() };
    let drive = config
        .restorable(&req.drive_id)
        .ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                crate::i18n::t("this_drive_isn_t_set_up_in_aeg"),
            )
        })?
        .clone();

    let mount_path = ensure_mounted_drive(&state, &req.drive_id).await?;
    let typed = req.passphrase.clone();
    let passphrase = resolve_passphrase(&config, &req.drive_id, req.passphrase)?;

    let restic = Restic::resolve(config.restic_path.as_deref()).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("backup_engine_missing_please_r"),
        )
    })?;
    let repo_path = PathBuf::from(mount_path).join(&drive.repository_path);
    let stats = if req.paths.is_empty() {
        restic
            .snapshot_stats(&repo_path, &passphrase, &req.snapshot_id)
            .await
    } else {
        restic
            .ls_files(&repo_path, &passphrase, &req.snapshot_id, &req.paths)
            .await
            .map(|files| crate::restic::SnapshotStats {
                total_size: files.iter().filter_map(|f| f.size).sum(),
                total_file_count: files.len() as u64,
            })
    }
    .map_err(|e| {
        forget_if_stale(&req.drive_id, typed.is_some(), &e);
        restic_err(e, &crate::i18n::t("could_not_read_backup_details"))
    })?;

    remember_typed(&state, &req.drive_id, typed).await;
    Ok(Json(SnapshotStatsResponse {
        total_size: stats.total_size,
        total_file_count: stats.total_file_count,
    }))
}

async fn browse_snapshot(
    State(state): State<SharedState>,
    Json(req): Json<BrowseRequest>,
) -> Result<Json<BrowseResponse>, (StatusCode, String)> {
    let config = { state.read().await.config.clone() };
    let drive = config
        .restorable(&req.drive_id)
        .ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                crate::i18n::t("this_drive_isn_t_set_up_in_aeg"),
            )
        })?
        .clone();

    let mount_path = ensure_mounted_drive(&state, &req.drive_id).await?;
    let typed = req.passphrase.clone();
    let passphrase = resolve_passphrase(&config, &req.drive_id, req.passphrase)?;

    let restic = Restic::resolve(config.restic_path.as_deref()).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("backup_engine_missing_please_r"),
        )
    })?;
    let repo_path = PathBuf::from(mount_path).join(&drive.repository_path);

    let dir = match req.path.as_deref().map(str::trim).filter(|p| !p.is_empty()) {
        Some(p) => p.to_string(),
        None => {
            let snapshots = restic
                .snapshots(&repo_path, &passphrase)
                .await
                .map_err(|e| {
                    forget_if_stale(&req.drive_id, typed.is_some(), &e);
                    restic_err(e, &crate::i18n::t("could_not_read_backups_from_th"))
                })?;
            let snapshot_paths = snapshots
                .into_iter()
                .find(|s| s.id == req.snapshot_id || s.id.starts_with(&req.snapshot_id))
                .map(|s| s.paths)
                .unwrap_or_default();
            Restic::browse_root(&snapshot_paths)
        }
    };

    let entries = restic
        .ls_dir(&repo_path, &passphrase, &req.snapshot_id, &dir)
        .await
        .map_err(|e| {
            forget_if_stale(&req.drive_id, typed.is_some(), &e);
            restic_err(e, &crate::i18n::t("could_not_read_the_contents_of"))
        })?;

    remember_typed(&state, &req.drive_id, typed).await;
    Ok(Json(BrowseResponse { entries }))
}

async fn restore_snapshot(
    State(state): State<SharedState>,
    Json(req): Json<RestoreRequest>,
) -> Result<Json<RestoreResponse>, (StatusCode, String)> {
    let choose_folder = || {
        (
            StatusCode::BAD_REQUEST,
            crate::i18n::t("choose_a_folder_to_restore_int"),
        )
    };
    let chosen = req
        .target_path
        .as_deref()
        .map(crate::backup::expand_home)
        .filter(|p| !p.as_os_str().is_empty());
    let new_folder = match &chosen {
        Some(path) if !path.is_absolute() => return Err(choose_folder()),
        Some(_) => None,
        None => Some(
            req.new_folder
                .as_deref()
                .and_then(crate::restore_folder::folder_name)
                .ok_or_else(choose_folder)?,
        ),
    };

    let config = { state.read().await.config.clone() };
    let drive = config
        .restorable(&req.drive_id)
        .ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                crate::i18n::t("this_drive_isn_t_set_up_in_aeg"),
            )
        })?
        .clone();
    // A check reads the whole backup with its own run of the backup engine: never a restore
    // next to it. Asked here first, so no folder is made for nothing; again below, for a check
    // that starts meanwhile.
    let checking = |g: &crate::state::AgentRuntimeState| {
        g.restore_tests.contains_key(&req.drive_id) || g.thorough_checks.contains_key(&req.drive_id)
    };
    if checking(&*state.read().await) {
        return Err(being_checked());
    }

    let mount_path = ensure_mounted_drive(&state, &req.drive_id).await?;
    let typed = req.passphrase.clone();
    let passphrase = resolve_passphrase(&config, &req.drive_id, req.passphrase)?;

    let restic = Restic::resolve(config.restic_path.as_deref()).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("backup_engine_missing_please_r"),
        )
    })?;

    let repo_path = PathBuf::from(mount_path.clone()).join(&drive.repository_path);
    // The new folder is made only once everything else checked out.
    let made_new = chosen.is_none();
    let target = match (chosen, new_folder) {
        (Some(path), _) => path,
        (None, name) => crate::restore_folder::desktop_dir()
            .zip(name)
            .and_then(|(desktop, name)| {
                crate::restore_folder::make_new(&desktop, &name)
                    .map_err(|e| error!("restore: new folder: {e}"))
                    .ok()
            })
            .ok_or_else(|| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    crate::i18n::t("couldn_t_make_restore_folder"),
                )
            })?,
    };
    // An empty new folder goes again when the restore doesn't happen or brings nothing back.
    let drop_empty = || {
        if made_new {
            let _ = std::fs::remove_dir(&target);
        }
    };
    let cancel = CancellationToken::new();
    {
        let mut guard = state.write().await;
        if guard.update_hold {
            drop_empty();
            return Err(updating());
        }
        if checking(&guard) {
            drop_empty();
            return Err(being_checked());
        }
        guard.restore_drive_id = Some(req.drive_id.clone());
        guard.restore_cancel_token = Some(cancel.clone());
    }
    let result = restic
        .restore_cancellable(
            &repo_path,
            &passphrase,
            &req.snapshot_id,
            &target,
            &req.include_paths,
            cancel.clone(),
        )
        .await
        .map_err(|e| {
            if cancel.is_cancelled() {
                return (
                    StatusCode::CONFLICT,
                    crate::i18n::t("restore_stopped_files_restored"),
                );
            }
            forget_if_stale(&req.drive_id, typed.is_some(), &e);
            restic_err(e, &crate::i18n::t("restore_failed_check_that_the"))
        });
    {
        let mut guard = state.write().await;
        guard.restore_drive_id = None;
        guard.restore_cancel_token = None;
    }
    if result.is_err() {
        drop_empty();
    }
    result?;
    // remove_dir only succeeds on an empty folder: the new folder got nothing.
    if made_new && std::fs::remove_dir(&target).is_ok() {
        return Err((
            StatusCode::UNPROCESSABLE_ENTITY,
            crate::i18n::t("nothing_was_restored"),
        ));
    }
    remember_typed(&state, &req.drive_id, typed).await;
    Ok(Json(RestoreResponse {
        status: "completed".to_string(),
        target_path: target.to_string_lossy().into_owned(),
    }))
}

/// Stops a running restore (the user clicked "Stop restore"). No-op if none runs.
async fn cancel_restore(State(state): State<SharedState>) -> StatusCode {
    if let Some(cancel) = state.read().await.restore_cancel_token.as_ref() {
        cancel.cancel();
    }
    StatusCode::NO_CONTENT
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

#[cfg(target_os = "linux")]
async fn do_eject(device: &FsPath) -> Result<(), (StatusCode, String)> {
    let status = crate::command("udisksctl")
        .arg("unmount")
        .arg("-b")
        .arg(device)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .context("unmount")
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                crate::i18n::t("couldn_t_eject_the_drive_close"),
            )
        })?;
    if !status.success() {
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("couldn_t_eject_the_drive_close"),
        ));
    }

    let status = crate::command("udisksctl")
        .arg("power-off")
        .arg("-b")
        .arg(device)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .context("power off")
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                crate::i18n::t("couldn_t_eject_the_drive_close"),
            )
        })?;
    if !status.success() {
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("couldn_t_eject_the_drive_close"),
        ));
    }
    Ok(())
}

#[cfg(target_os = "macos")]
async fn do_eject(device: &FsPath) -> Result<(), (StatusCode, String)> {
    let status = crate::command("diskutil")
        .arg("eject")
        .arg(device)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .context("diskutil eject")
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                crate::i18n::t("couldn_t_eject_the_drive_close"),
            )
        })?;
    if !status.success() {
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("couldn_t_eject_the_drive_close"),
        ));
    }
    Ok(())
}

#[cfg(target_os = "windows")]
async fn do_eject(device: &FsPath) -> Result<(), (StatusCode, String)> {
    // device is the mount path (e.g. "E:\"); validate it's a drive root before it reaches a shell command.
    let drive = windows_drive_root_letter(device).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            crate::i18n::t("couldn_t_identify_the_drive_un"),
        )
    })?;
    let script = format!(
        "(New-Object -comObject Shell.Application).Namespace(17).ParseName('{}\\').InvokeVerb('Eject')",
        drive
    );
    let status = crate::command("powershell")
        .args(["-NoProfile", "-Command", &script])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .await
        .context("powershell eject")
        .map_err(|_| {
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                crate::i18n::t("couldn_t_eject_the_drive_close"),
            )
        })?;
    if !status.success() {
        return Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("couldn_t_eject_the_drive_close"),
        ));
    }
    Ok(())
}

/// Validates a Windows drive letter (e.g. "E:\" or "E:") and returns the bare "E:" form,
/// so only a single drive letter can ever reach the PowerShell command line.
#[cfg(any(target_os = "windows", test))]
fn windows_drive_root_letter(path: &FsPath) -> Option<String> {
    let s = path.to_str()?;
    let bytes = s.as_bytes();
    if bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' {
        Some((bytes[0] as char).to_ascii_uppercase().to_string() + ":")
    } else {
        None
    }
}

async fn eject_drive(
    State(_state): State<SharedState>,
    Json(req): Json<EjectRequest>,
) -> Result<Json<BackupStartResponse>, (StatusCode, String)> {
    let mount_path = PathBuf::from(req.mount_path);
    let result = match resolve_device_for_mount(&mount_path) {
        Some(device) => do_eject(&device).await,
        None => Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("drive_not_found_unplug_it_and"),
        )),
    };
    // Ejected from the tray: the window isn't shown, so the result comes as a notification.
    if req.notify {
        match &result {
            Ok(()) => crate::notifications::notify(
                &crate::i18n::t("drive_ejected"),
                &crate::i18n::t("it_s_now_safe_to_unplug_the_dr"),
            ),
            Err((_, msg)) => {
                crate::notifications::notify(&crate::i18n::t("couldnt_eject_title"), msg)
            }
        }
    }
    result?;

    Ok(Json(BackupStartResponse {
        status: "ejected".to_string(),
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

    fn two_backups() -> crate::config::AgentConfig {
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

    #[test]
    fn setup_again_without_remember_keeps_options_but_not_the_passphrase() {
        let mut config = two_backups();
        let known = config.trusted_drives.get_mut("d1").unwrap();
        known.options.exclude_patterns = vec!["*.iso".into()];
        let options = super::setup_options(Some(known), false);
        assert!(!options.remember_passphrase);
        assert_eq!(options.exclude_patterns, vec!["*.iso".to_string()]);
        let fresh = super::setup_options(None, true);
        assert!(fresh.remember_passphrase);
        assert_eq!(fresh, crate::config::BackupOptions::default());
    }

    #[test]
    fn setup_with_ask_every_time_forgets_a_saved_passphrase() {
        use crate::keychain;
        let id = "setup-keep-passphrase";
        // Nothing saved yet: forgetting is a no-op.
        super::keep_passphrase(id, "first words", false);
        assert_eq!(keychain::get_passphrase(id).unwrap(), None);
        super::keep_passphrase(id, "first words", true);
        assert_eq!(
            keychain::get_passphrase(id).unwrap().as_deref(),
            Some("first words")
        );
        super::keep_passphrase(id, "first words", false);
        assert_eq!(keychain::get_passphrase(id).unwrap(), None);
    }

    #[tokio::test]
    async fn a_saved_passphrase_changed_elsewhere_is_asked_for_once_then_saved_again() {
        use super::*;
        let binary = std::fs::read_dir(
            FsPath::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src-tauri/binaries"),
        )
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .find(|p| {
            p.file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("aegis-restic-"))
        });
        let (Some(restic), Some(binary)) = (Restic::for_test("laptop"), binary) else {
            eprintln!("skipping: no restic binary (run scripts/fetch-restic.sh)");
            return;
        };
        let mount = std::env::temp_dir().join(format!("aegis-ipc-stale-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&mount);
        let id = "stale-saved";
        let mut config = AgentConfig::default();
        config.restic_path = Some(binary.to_string_lossy().into_owned());
        let drive: TrustedDrive = serde_json::from_value(serde_json::json!({
            "drive_id": id, "label": id, "repository_path": "repo",
            "repository_id": null, "last_seen_epoch": null
        }))
        .unwrap();
        config.trusted_drives.insert(id.into(), drive);
        let state: SharedState = std::sync::Arc::new(tokio::sync::RwLock::new(
            crate::state::AgentRuntimeState::new(config, None),
        ));
        {
            let mut g = state.write().await;
            g.drive_status.connected = true;
            g.drive_status.trusted = true;
            g.drive_status.instance_ids = vec![id.into()];
            g.drive_status.mount_path = Some(mount.to_string_lossy().into());
        }
        let repo = mount.join("repo");
        restic.init_repo(&repo, "old everyday").await.unwrap();
        keychain::store_passphrase(id, "old everyday").unwrap();
        // Changed on another computer.
        restic
            .change_passphrase(&repo, "old everyday", "new everyday", None, || Ok(()))
            .await
            .unwrap();
        let list = |typed: Option<&str>| {
            list_snapshots(
                State(state.clone()),
                Json(SnapshotsRequest {
                    drive_id: id.into(),
                    passphrase: typed.map(String::from),
                }),
            )
        };
        let saved = || keychain::get_passphrase(id).unwrap();
        let wrong = (StatusCode::BAD_REQUEST, crate::i18n::t("wrong_passphrase"));

        // A wrong typed one leaves the saved one alone.
        assert_eq!(list(Some("typo everyday")).await.unwrap_err(), wrong);
        assert_eq!(saved().as_deref(), Some("old everyday"));
        // The saved one fails: forgotten, so the app asks for the new one.
        assert_eq!(list(None).await.unwrap_err(), wrong);
        assert_eq!(saved(), None);
        // Typed once, it opens the backup and is saved: not asked again.
        assert!(list(Some("new everyday")).await.is_ok());
        assert_eq!(saved().as_deref(), Some("new everyday"));
        assert!(list(None).await.is_ok());
        let _ = std::fs::remove_dir_all(&mount);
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
    async fn thorough_check_is_refused_while_its_backup_is_busy() {
        use super::*;
        let state: SharedState = std::sync::Arc::new(tokio::sync::RwLock::new(
            crate::state::AgentRuntimeState::new(two_backups(), None),
        ));
        let ask = |id: &str| {
            check_thoroughly(
                State(state.clone()),
                Json(BackupRequest {
                    drive_id: id.into(),
                    passphrase: Some("x".into()),
                }),
            )
        };
        state.write().await.running_drive_ids.insert("d1".into());
        assert_eq!(ask("d1").await.unwrap_err(), in_use(), "backing up");
        state.write().await.running_drive_ids.clear();
        state
            .write()
            .await
            .thorough_checks
            .insert("d1".into(), CancellationToken::new());
        assert_eq!(ask("d1").await.unwrap_err(), in_use(), "already checking");
        // The other backup isn't held up: it gets as far as needing its drive.
        assert_ne!(ask("d2").await.unwrap_err(), in_use());
    }

    #[tokio::test]
    async fn restore_is_refused_while_its_backup_is_checked() {
        use super::*;
        let state: SharedState = std::sync::Arc::new(tokio::sync::RwLock::new(
            crate::state::AgentRuntimeState::new(two_backups(), None),
        ));
        let restore = |id: &str| {
            let req: RestoreRequest = serde_json::from_value(serde_json::json!({
                "drive_id": id, "snapshot_id": "s1", "passphrase": "x",
                "target_path": std::env::temp_dir(), "include_paths": []
            }))
            .unwrap();
            restore_snapshot(State(state.clone()), Json(req))
        };
        state
            .write()
            .await
            .thorough_checks
            .insert("d1".into(), CancellationToken::new());
        assert_eq!(
            restore("d1").await.unwrap_err(),
            being_checked(),
            "thorough check"
        );
        state.write().await.thorough_checks.clear();
        state
            .write()
            .await
            .restore_tests
            .insert("d1".into(), CancellationToken::new());
        assert_eq!(
            restore("d1").await.unwrap_err(),
            being_checked(),
            "restore check"
        );
        // The other backup isn't held up: it gets as far as needing its drive.
        assert_ne!(restore("d2").await.unwrap_err(), being_checked());
    }

    #[tokio::test]
    async fn forgetting_without_the_name_only_works_for_get_files_back() {
        use super::*;
        let state: SharedState = std::sync::Arc::new(tokio::sync::RwLock::new(
            crate::state::AgentRuntimeState::new(two_backups(), None),
        ));
        let forget = discontinue_drive(
            State(state.clone()),
            Json(DiscontinueDriveRequest {
                drive_id: "d1".into(),
                confirm_label: String::new(),
                wipe: false,
            }),
        )
        .await;
        assert_eq!(forget.unwrap_err().0, StatusCode::BAD_REQUEST);
        assert!(state.read().await.config.trusted_drives.contains_key("d1"));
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

    #[test]
    fn previous_computers_keeps_newest_per_host() {
        let snap = |host: &str, time: &str, path: &str| crate::restic::SnapshotInfo {
            id: "ab".into(),
            time: time.into(),
            hostname: Some(host.into()),
            tags: None,
            paths: vec![path.into()],
        };
        let out = super::previous_computers(vec![
            snap("laptop", "2026-01-01T10:00:00Z", "/old"),
            snap("laptop", "2026-02-01T10:00:00Z", "/home/k/Firma"),
            snap("office", "2026-03-01T10:00:00Z", "C:\\Firma"),
        ]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].host, "office");
        assert_eq!(out[1].folders, vec!["/home/k/Firma".to_string()]);
        // `Foo` and `Foo.local` are one computer: the newest one shows.
        let out = super::previous_computers(vec![
            snap("Foo", "2026-01-01T10:00:00Z", "/old"),
            snap("Foo.local", "2026-02-01T10:00:00Z", "/new"),
        ]);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].folders, vec!["/new".to_string()]);
    }

    #[test]
    fn continued_backup_keeps_last_backup_time_and_folders() {
        let here = std::env::temp_dir().to_string_lossy().to_string();
        let gone = std::env::temp_dir()
            .join(format!("aegis-gone-{}", std::process::id()))
            .to_string_lossy()
            .to_string();
        // A crafted drive's folders that aren't usable ones: a file, the whole disk, a relative
        // path and one that climbs out of a folder.
        let file = std::env::temp_dir().join(format!("aegis-file-{}", std::process::id()));
        std::fs::write(&file, b"x").unwrap();
        let file = file.to_string_lossy().to_string();
        let root = std::path::Path::new(&here)
            .ancestors()
            .last()
            .unwrap()
            .to_string_lossy()
            .to_string();
        let climbs = format!("{here}{}..", std::path::MAIN_SEPARATOR);
        let snap = |host: &str, time: &str, paths: &[&str]| crate::restic::SnapshotInfo {
            id: "ab".into(),
            time: time.into(),
            hostname: Some(host.into()),
            tags: None,
            paths: paths.iter().map(|p| p.to_string()).collect(),
        };
        let snaps = vec![
            snap(
                "this-pc",
                "2026-12-06T10:00:00+01:00",
                &[&here, &gone, &file, &root, ".", &climbs],
            ),
            snap("this-pc", "2026-12-01T10:00:00Z", &["/old"]),
            snap("other-pc", "2026-12-07T10:00:00Z", &["/other"]),
        ];
        // The card shows this computer's newest backup, not the newer one from another computer.
        assert_eq!(
            super::newest_snapshot_epoch(&snaps, "this-pc"),
            Some(1_796_547_600)
        );
        assert_eq!(super::newest_snapshot_epoch(&snaps, "new-pc"), None);
        // A new, empty backup was never backed up.
        assert_eq!(super::newest_snapshot_epoch(&[], "this-pc"), None);
        // A backup dated in the future is skipped: the newest believable one counts.
        let mut future = snaps.clone();
        future.push(snap("this-pc", "2999-01-01T00:00:00Z", &["/later"]));
        assert_eq!(
            super::newest_snapshot_epoch(&future, "this-pc"),
            Some(1_796_547_600)
        );
        let only_future = vec![snap("this-pc", "2999-01-01T00:00:00Z", &["/later"])];
        assert_eq!(super::newest_snapshot_epoch(&only_future, "this-pc"), None);
        // Folders come from the same backup as the time, not from the future-dated one.
        assert_eq!(
            super::continued_folders(&future, "this-pc")
                .unwrap()
                .iter()
                .map(|f| f.path.as_str())
                .collect::<Vec<_>>(),
            vec![here.as_str()]
        );
        assert!(super::continued_folders(&only_future, "this-pc").is_none());
        // A `\\?\` path to a real folder here and a network share are left out.
        #[cfg(windows)]
        {
            let verbatim = format!(r"\\?\{here}");
            let device = vec![snap(
                "this-pc",
                "2026-12-06T10:00:00Z",
                &[&verbatim, r"\\localhost\C$\Windows"],
            )];
            assert!(super::continued_folders(&device, "this-pc").is_none());
        }

        // Folders come from this computer's newest backup; the one not here, the file, the whole
        // disk, the relative path and the climbing one are left out.
        let folders = super::continued_folders(&snaps, "this-pc").unwrap();
        std::fs::remove_file(&file).unwrap();
        assert_eq!(
            folders.iter().map(|f| f.path.as_str()).collect::<Vec<_>>(),
            vec![here.as_str()]
        );
        // Nothing from this computer: another computer's folders aren't used.
        assert!(super::continued_folders(&snaps, "new-pc").is_none());
        // No folder left: None, so the backup uses the default folders.
        let none_here = vec![snap("this-pc", "2026-12-06T10:00:00Z", &[&gone])];
        assert!(super::continued_folders(&none_here, "this-pc").is_none());
        assert!(super::continued_folders(&[], "this-pc").is_none());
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

    #[test]
    fn windows_drive_root_letter_validates() {
        use super::windows_drive_root_letter;
        use std::path::Path;
        assert_eq!(
            windows_drive_root_letter(Path::new("e:\\")),
            Some("E:".to_string())
        );
        assert_eq!(
            windows_drive_root_letter(Path::new("E:")),
            Some("E:".to_string())
        );
        assert_eq!(windows_drive_root_letter(Path::new("/mnt/e")), None);
        assert_eq!(windows_drive_root_letter(Path::new("")), None);
    }
}

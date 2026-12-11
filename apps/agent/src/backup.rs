use crate::config::{BackupOptions, BackupSource, TrustedDrive};
use crate::i18n::{t, tr};
use crate::logging::Redact;
use crate::notifications;
use crate::restic::{Restic, SnapshotInfo};
use crate::retention::RetentionPolicy;
use crate::state::{
    codes, AgentRuntimeState, BackupProgress, RunPhase, RunResult, RunStatus, SharedState,
};
use crate::verify::{deep_verify, quick_verify};
use anyhow::Context;
use directories::BaseDirs;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};

pub async fn run_backup(
    state: SharedState,
    drive_id: String,
    mount_path: PathBuf,
    passphrase: String,
) -> anyhow::Result<RunResult> {
    debug!(
        "backup: starting drive_id={} mount_path={}",
        drive_id,
        mount_path.display()
    );
    // Stops the backup when its drive is unplugged or the user stops it.
    let cancel = CancellationToken::new();
    // How its card looked before this run, for when the user stops it.
    let previous = {
        let mut guard = state.write().await;
        guard
            .running_cancel_tokens
            .insert(drive_id.clone(), cancel.clone());
        guard.stopped_backups.remove(&drive_id);
        guard
            .last_runs
            .get(&drive_id)
            .filter(|run| run.finished_epoch.is_some())
            .cloned()
    };
    // Backups to the same drive run one after another: a USB stick isn't faster with two at once.
    let turn = drive_turn(&mount_path);
    let _turn = match turn.clone().try_lock_owned() {
        Ok(guard) => guard,
        Err(_) => {
            state.write().await.backup_progress.insert(
                drive_id.clone(),
                BackupProgress {
                    message: t("waiting_for_other_backup"),
                    ..Default::default()
                },
            );
            tokio::select! {
                guard = turn.lock_owned() => guard,
                _ = cancel.cancelled() => {
                    // Unplugged instead: usb.rs already recorded that.
                    undo_stopped(&state, &drive_id, previous).await;
                    return Err(anyhow::anyhow!("backup stopped before it started"));
                }
            }
        }
    };
    let started_epoch = now_epoch();
    set_phase(
        &state,
        &drive_id,
        RunPhase::BackingUp,
        RunStatus::Partial,
        &t("starting_backup"),
        started_epoch,
        None,
    )
    .await;

    let drive_label = {
        let guard = state.read().await;
        guard
            .config
            .trusted_drives
            .get(&drive_id)
            .and_then(|d| d.label.clone())
            .unwrap_or_else(|| drive_id.chars().take(12).collect::<String>())
    };
    notifications::notify_backup_started(&drive_label);

    let outcome: anyhow::Result<RunResult> = async {
        let config = { state.read().await.config.clone() };
        let restic = Restic::resolve(config.restic_path.as_deref()).context("resolve restic")?;

        let repo_path = config
            .repository_path_for(&drive_id, &mount_path)
            .ok_or_else(|| anyhow::anyhow!("unknown drive"))?;
        let options = config.trusted_drives[&drive_id].options.clone();
        debug!("backup: repo_path={}", repo_path.display());

        let mut repo_initialized = repo_path.join("config").exists();
        if !repo_initialized {
            debug!(
                "backup: initializing restic repository at {}",
                repo_path.display()
            );
            let repo_id = restic.init_repo(&repo_path, &passphrase).await?;
            repo_initialized = true;
            update_repo_id(&state, &drive_id, &repo_id).await?;
        }

        if !repo_initialized {
            return Err(anyhow::anyhow!("repository not initialized"));
        }

        let (sources, missing) = split_sources(&config.backup_sources_for_drive(&drive_id));
        if sources.is_empty() {
            return Err(anyhow::anyhow!(NO_FOLDERS));
        }
        debug!(
            "backup: sources count={} paths={:?}",
            sources.len(),
            sources
                .iter()
                .map(|p| p.display().to_string())
                .collect::<Vec<_>>()
        );

        if make_room_allowed(&options, drive_almost_full(&mount_path))? {
            set_phase(
                &state,
                &drive_id,
                RunPhase::Pruning,
                RunStatus::Partial,
                &t("cleaning_up_old_backups"),
                started_epoch,
                None,
            )
            .await;
            if let Some(date) = make_room(&restic, &repo_path, &passphrase, &mount_path).await {
                notifications::notify_made_room(&drive_label, &date);
            }
            set_phase(
                &state,
                &drive_id,
                RunPhase::BackingUp,
                RunStatus::Partial,
                &t("starting_backup"),
                started_epoch,
                None,
            )
            .await;
        }

        let (progress_tx, mut progress_rx) = mpsc::channel(64);
        let restic_clone = restic.clone();
        let repo_path_clone = repo_path.clone();
        let passphrase_clone = passphrase.clone();
        let sources_clone = sources.clone();
        let includes = options.include_patterns.clone();
        let excludes = options.exclude_patterns.clone();
        let cancel_backup = cancel.clone();
        let backup_handle = tokio::spawn(async move {
            restic_clone
                .backup_with_progress(
                    &repo_path_clone,
                    &passphrase_clone,
                    &sources_clone,
                    &includes,
                    &excludes,
                    progress_tx,
                    cancel_backup,
                )
                .await
        });

        let state_progress = state.clone();
        let drive_id_progress = drive_id.clone();
        tokio::spawn(async move {
            while let Some(report) = progress_rx.recv().await {
                let pct = (report.percent_done * 100.0) as u32;
                let progress = BackupProgress {
                    percent_done: report.percent_done,
                    message: tr(
                        "backing_up_files",
                        &[
                            ("pct", &pct.to_string()),
                            ("done", &report.files_done.to_string()),
                            ("total", &report.total_files.to_string()),
                        ],
                    ),
                    files_done: report.files_done,
                    total_files: report.total_files,
                    bytes_done: report.bytes_done,
                    total_bytes: report.total_bytes,
                };
                let mut guard = state_progress.write().await;
                guard
                    .backup_progress
                    .insert(drive_id_progress.clone(), progress.clone());
                let id = Some(drive_id_progress.as_str());
                // Only the running run: a late report must not change a result already shown.
                if let Some(run) = guard
                    .last_run
                    .as_mut()
                    .filter(|r| r.drive_id.as_deref() == id && r.finished_epoch.is_none())
                {
                    run.message = progress.message.clone();
                }
                if let Some(run) = guard
                    .last_runs
                    .get_mut(&drive_id_progress)
                    .filter(|r| r.finished_epoch.is_none())
                {
                    run.message = progress.message;
                }
            }
        });

        let summary = backup_handle.await.context("backup task join")??;
        debug!(
            "backup: restic backup completed snapshot_id={:?}",
            summary.snapshot_id
        );

        // Compared with this backup's previous run. A hold, once set, stays until the user
        // confirms; this run already keeps every old version.
        let held = {
            let mut guard = state.write().await;
            match guard.config.trusted_drives.get_mut(&drive_id) {
                Some(drive) => {
                    let o = &mut drive.options;
                    if note_run(o, &summary, !missing.is_empty()) {
                        warn!("many files changed or disappeared: old versions are kept");
                    }
                    o.cleanup_hold
                }
                None => options.cleanup_hold,
            }
        };

        let mut interrupted = false;
        let (mut status, mut message, mut code) = if !missing.is_empty() {
            (
                RunStatus::Partial,
                format!(
                    "{}{}",
                    tr("folders_not_found", &[("folders", &missing.join(", "))]),
                    if summary.incomplete {
                        format!(" {}", t("some_files_also_skipped"))
                    } else {
                        String::new()
                    }
                ),
                Some(codes::FOLDERS_NOT_FOUND),
            )
        } else if summary.incomplete {
            (
                RunStatus::Partial,
                t("files_skipped"),
                Some(codes::FILES_SKIPPED),
            )
        } else {
            (RunStatus::Success, t("everything_saved"), None)
        };

        if options.quick_verify {
            set_phase(
                &state,
                &drive_id,
                RunPhase::VerifyingQuick,
                RunStatus::Partial,
                &t("checking_backup"),
                started_epoch,
                summary.snapshot_id.clone(),
            )
            .await;
            if let Err(err) = quick_verify(&restic, &repo_path, &passphrase).await {
                error!("Quick verify failed: {}", Redact::new(err));
                status = RunStatus::Partial;
                message = t("verify_failed");
                code = Some(codes::CHECK_FAILED);
            }
        }

        if options.deep_verify {
            set_phase(
                &state,
                &drive_id,
                RunPhase::VerifyingDeep,
                RunStatus::Partial,
                &t("checking_backup_thoroughly"),
                started_epoch,
                summary.snapshot_id.clone(),
            )
            .await;
            if let Err(err) = deep_verify(&restic, &repo_path, &passphrase).await {
                error!("Deep verify failed: {}", Redact::new(err));
                status = RunStatus::Partial;
                message = t("verify_failed");
                code = Some(codes::CHECK_FAILED);
            }
        }

        if status == RunStatus::Success && may_thin(&options.retention, held) {
            set_phase(
                &state,
                &drive_id,
                RunPhase::Pruning,
                RunStatus::Partial,
                &t("cleaning_up_old_backups"),
                started_epoch,
                summary.snapshot_id.clone(),
            )
            .await;
            if let Err(err) =
                apply_retention(&restic, &repo_path, &passphrase, &options.retention).await
            {
                error!("Retention failed: {}", Redact::new(err));
                status = RunStatus::Partial;
                message = t("cleanup_failed");
                code = Some(codes::CLEANUP_FAILED);
            }
        }

        let drive_connected = {
            let guard = state.read().await;
            guard.drive_status.has_instance(&drive_id)
        };
        if !drive_connected {
            interrupted = true;
            status = RunStatus::Failed;
            message = t("unplugged_during_backup");
            code = Some(codes::UNPLUGGED);
        }

        if !interrupted {
            let sources = config.backup_sources_for_drive(&drive_id);
            let previous = config
                .trusted_drives
                .get(&drive_id)
                .map(|d| d.file_counts.clone())
                .unwrap_or_default();
            set_phase(
                &state,
                &drive_id,
                RunPhase::VerifyingQuick,
                RunStatus::Partial,
                &t("checking_backup"),
                started_epoch,
                summary.snapshot_id.clone(),
            )
            .await;
            match count_source_files(sources.clone()).await {
                Ok(counts) => {
                    for key in shrunk_folders(&previous, &counts) {
                        if let Some(source) = sources.iter().find(|s| s.path == key) {
                            let name = crate::ipc::display_label(source);
                            notifications::notify_folder_shrank(&name);
                            message = format!(
                                "{message} {}",
                                tr("folder_has_far_fewer_files", &[("name", &name)])
                            );
                        }
                    }
                    let mut guard = state.write().await;
                    if let Some(drive) = guard.config.trusted_drives.get_mut(&drive_id) {
                        drive.file_counts = next_counts(&previous, counts, &sources);
                    }
                }
                Err(err) => warn!("counting files failed: {}", Redact::new(err)),
            }
        }

        let finished_epoch = now_epoch();
        let repository_id = {
            let guard = state.read().await;
            guard
                .config
                .trusted_drives
                .get(&drive_id)
                .and_then(|drive| drive.repository_id.clone())
        };
        Ok(RunResult {
            drive_id: Some(drive_id.clone()),
            status,
            phase: RunPhase::Completed,
            started_epoch,
            finished_epoch: Some(finished_epoch),
            message,
            interrupted,
            snapshot_id: summary.snapshot_id,
            repository_id,
            data_added: summary.data_added,
            files_processed: summary.files_processed,
            drive_almost_full: false,
            code: code.map(str::to_string),
            extra: Default::default(),
        })
    }
    .await;

    match outcome {
        Ok(mut result) => {
            if result.status == RunStatus::Success {
                let kit_assets = state.read().await.kit_dir.clone();
                let root = mount_path.clone();
                let kit = tokio::task::spawn_blocking(move || {
                    crate::kit::refresh(&root, kit_assets.as_deref())
                })
                .await;
                match kit {
                    Ok(Ok(true)) => info!("restore kit on drive updated"),
                    Ok(Err(err)) => warn!("restore kit update failed: {}", Redact::new(err)),
                    _ => {}
                }
                if drive_almost_full(&mount_path) {
                    result.drive_almost_full = true;
                    notifications::notify_drive_almost_full(&drive_label);
                }
            }
            notifications::notify_backup_finished(&drive_label, &result.status, result.interrupted);
            let mut guard = state.write().await;
            // The first backup made on this computer: check that its files come back.
            let test_restore = result.status != RunStatus::Failed
                && !result.interrupted
                && result.snapshot_id.is_some()
                && first_backup_here(guard.config.trusted_drives.get(&drive_id));
            if test_restore {
                // Registered with the result, so the app never sees the backup done but no check.
                guard
                    .restore_tests
                    .insert(drive_id.clone(), CancellationToken::new());
            }
            // It finished before the stop reached it.
            guard.stopped_backups.remove(&drive_id);
            guard.record_run(result.clone());
            guard.config.update_last_run(&result);
            guard.config.update_last_seen(&drive_id);
            let epoch = result.finished_epoch.unwrap_or_else(now_epoch);
            guard
                .config
                .update_last_backup(&drive_id, epoch, result.snapshot_id.clone());
            let _ = guard.config.save();
            drop(guard);
            if test_restore {
                // Waits for this backup's turn on the drive to end.
                let check = crate::restore_test::run(
                    state.clone(),
                    drive_id.clone(),
                    mount_path.clone(),
                    passphrase.clone(),
                    result.snapshot_id.clone(),
                );
                tokio::spawn(async move {
                    if let Err(err) = check.await {
                        warn!("restore check failed: {}", Redact::new(err));
                    }
                });
            }
            Ok(result)
        }
        Err(err) => {
            // Only a run ended by the stop itself; a real problem (drive full, ...) still shows.
            if stopped_by_cancel(&err) && undo_stopped(&state, &drive_id, previous).await {
                info!("backup stopped by the user");
                return Err(err);
            }
            let drive_connected = {
                let guard = state.read().await;
                guard.drive_status.has_instance(&drive_id)
            };
            let interrupted = !drive_connected;
            let (code, key) = failure(&err, interrupted);
            let message = t(key);
            let result = RunResult {
                drive_id: Some(drive_id.clone()),
                status: RunStatus::Failed,
                phase: RunPhase::Completed,
                started_epoch,
                finished_epoch: Some(now_epoch()),
                message: message.to_string(),
                interrupted,
                snapshot_id: None,
                repository_id: None,
                data_added: None,
                files_processed: None,
                drive_almost_full: false,
                code: Some(code.to_string()),
                extra: Default::default(),
            };
            notifications::notify_backup_finished(
                &drive_label,
                &RunStatus::Failed,
                result.interrupted,
            );
            record_failure(&mut *state.write().await, &drive_id, result);
            Err(err)
        }
    }
}

const NO_FOLDERS: &str = "None of the folders to back up were found on this computer. \
     Choose them under Your drives, Edit folders.";

const HOLD_FULL: &str = "The drive is almost full and old versions are kept after a mass change.";

/// What went wrong in a run that failed with `err`: its code and the locale key of the card's
/// message. The error's own text stays in the log.
fn failure(err: &anyhow::Error, interrupted: bool) -> (&'static str, &'static str) {
    // Aegis's copy of the backup program is missing or can't start.
    let no_engine = err
        .chain()
        .any(|e| matches!(e.to_string().as_str(), "resolve restic" | "spawn restic"));
    let is = |text: &str| err.to_string() == text;
    if interrupted {
        (codes::UNPLUGGED, "unplugged_during_backup")
    } else if no_engine {
        (codes::ENGINE_MISSING, "backup_engine_missing_please_r")
    } else if is(crate::restic::WRONG_PASSPHRASE) {
        (codes::WRONG_PASSPHRASE, "wrong_passphrase")
    } else if is(crate::restic::DRIVE_READ_ONLY) {
        (codes::DRIVE_READ_ONLY, "drive_read_only")
    } else if is(crate::restic::DRIVE_FULL) {
        (codes::DRIVE_FULL, "drive_full")
    } else if is(NO_FOLDERS) {
        (codes::FOLDERS_NOT_FOUND, "no_folders_found")
    } else if is(HOLD_FULL) {
        (codes::HELD_DRIVE_FULL, "kept_old_versions_drive_full")
    } else {
        (codes::FAILED, "backup_did_not_finish")
    }
}

/// The run ended because its cancel fired, not because something went wrong.
fn stopped_by_cancel(err: &anyhow::Error) -> bool {
    err.chain()
        .any(|e| e.to_string() == crate::restic::BACKUP_CANCELLED)
}

/// If the user stopped this backup (POST /v1/backup/cancel), its card goes back to how it was
/// before the run (`previous`). False if they didn't.
///
/// If the stopped run was the latest of all, the latest becomes `previous`; for a first run, the
/// most recent run of another backup: latest `finished_epoch`, or `started_epoch` for a run that
/// hasn't finished.
async fn undo_stopped(state: &SharedState, drive_id: &str, previous: Option<RunResult>) -> bool {
    let mut guard = state.write().await;
    if !guard.stopped_backups.contains_key(drive_id) {
        return false;
    }
    match &previous {
        Some(run) => guard.last_runs.insert(drive_id.to_string(), run.clone()),
        None => guard.last_runs.remove(drive_id),
    };
    if guard.last_run.as_ref().and_then(|r| r.drive_id.as_deref()) == Some(drive_id) {
        let latest = previous.or_else(|| {
            guard
                .last_runs
                .values()
                .max_by_key(|r| r.finished_epoch.unwrap_or(r.started_epoch))
                .cloned()
        });
        guard.last_run = latest;
    }
    true
}

/// Keeps a failed run as its backup's last result.
fn record_failure(state: &mut AgentRuntimeState, drive_id: &str, result: RunResult) {
    // A run of a backup not set up here has nothing to keep, so nothing is written.
    if state.config.update_last_run(&result) {
        if let Err(save) = state.config.save() {
            warn!("saving the last run failed: {}", Redact::new(save));
        }
    }
    // A real problem wins over a Stop that came too late to cause it.
    state.stopped_backups.remove(drive_id);
    state.record_run(result);
}

/// A mass change: more than this share (percent) of the previous backup's files...
const MASS_CHANGE_PERCENT: u64 = 30;
/// ...and at least this many files changed, or disappeared.
const MASS_CHANGE_MIN_FILES: u64 = 200;

/// True when this run changed or lost many of the files the previous run saw (`previous`).
/// Unknown previous count (the first backup, or the last one was made before 1.1): never.
fn mass_change(previous: Option<u64>, changed: u64, now: u64) -> bool {
    let Some(previous) = previous else {
        return false;
    };
    let many = |n: u64| n >= MASS_CHANGE_MIN_FILES && n * 100 > previous * MASS_CHANGE_PERCENT;
    many(changed) || many(previous.saturating_sub(now))
}

/// No backup was made to it from this computer yet, so the next one gets the restore check. A
/// backup continued from the drive already has a last-backup time, but no snapshot of ours.
fn first_backup_here(drive: Option<&TrustedDrive>) -> bool {
    drive.is_some_and(|d| d.last_backup_snapshot_id.is_none())
}

/// Records this run's file count and sets the hold on a mass change. True if it set the hold now.
/// A run with a folder not found (e.g. a disk not plugged in) is skipped: it would look like mass
/// deletion and lower the count the next run is compared with.
fn note_run(
    o: &mut BackupOptions,
    summary: &crate::restic::BackupSummary,
    folders_missing: bool,
) -> bool {
    let Some(now) = summary.files_processed.filter(|_| !folders_missing) else {
        return false;
    };
    let changed = summary.files_changed.unwrap_or(0);
    let hold_now = !o.cleanup_hold && mass_change(o.last_file_count, changed, now);
    o.cleanup_hold |= hold_now;
    o.last_file_count = Some(now);
    hold_now
}

/// Before a backup: make room on an almost full drive if this backup does that. During a hold
/// nothing is deleted, so the backup stops instead (`HOLD_FULL`).
fn make_room_allowed(options: &BackupOptions, almost_full: bool) -> anyhow::Result<bool> {
    if !(options.delete_oldest_when_full && almost_full) {
        return Ok(false);
    }
    if options.cleanup_hold {
        return Err(anyhow::anyhow!(HOLD_FULL));
    }
    Ok(true)
}

/// After a backup: cleanup thins out old versions if it is on and no hold keeps them.
fn may_thin(retention: &RetentionPolicy, held: bool) -> bool {
    retention.enabled && !held
}

/// One lock per drive (mount path); held for the whole backup or restore check.
pub(crate) fn drive_turn(mount: &Path) -> Arc<tokio::sync::Mutex<()>> {
    type Turns = std::sync::Mutex<HashMap<PathBuf, Arc<tokio::sync::Mutex<()>>>>;
    static TURNS: OnceLock<Turns> = OnceLock::new();
    TURNS
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .entry(mount.to_path_buf())
        .or_default()
        .clone()
}

/// Folders that exist (for restic) and the labels of those that don't (for the user).
/// Paths are only used for restic; never surface them in logs or UI.
fn split_sources(sources: &[BackupSource]) -> (Vec<PathBuf>, Vec<String>) {
    let mut found = Vec::new();
    let mut missing = Vec::new();
    for source in sources {
        let path = expand_home(&source.path);
        if path.exists() {
            found.push(path);
        } else {
            missing.push(source.label.clone());
        }
    }
    (found, missing)
}

/// `~/x` → `<home>/x` (UI shows and accepts home-relative paths on every OS).
pub(crate) fn expand_home(path: &str) -> PathBuf {
    let path = path.trim();
    match (path.strip_prefix("~/"), BaseDirs::new()) {
        (Some(rest), Some(dirs)) => dirs.home_dir().join(rest),
        _ => PathBuf::from(path),
    }
}

/// Regular files per existing source folder, keyed by source path. Symlinks are not followed;
/// unreadable entries below the folder are skipped.
async fn count_source_files(sources: Vec<BackupSource>) -> anyhow::Result<HashMap<String, u64>> {
    tokio::task::spawn_blocking(move || {
        let mut counts = HashMap::new();
        for source in sources {
            let root = expand_home(&source.path);
            if root.exists() {
                counts.insert(source.path, count_files(&root)?);
            }
        }
        Ok(counts)
    })
    .await?
}

fn count_files(root: &Path) -> std::io::Result<u64> {
    walk_folder(root, None, false).map(|m| m.files)
}

/// Size of a folder's files, as `POST /v1/folders/size` reports it.
#[derive(Debug, serde::Serialize, PartialEq)]
pub(crate) struct FolderSize {
    pub bytes: u64,
    pub files: u64,
    /// False when `deadline` passed first: the folder holds at least this much.
    pub complete: bool,
}

/// Regular files below `root` and their bytes. Symlinks are not followed; unreadable entries
/// below the folder are skipped. Stops at `deadline` with what it has counted so far.
pub(crate) fn measure_folder(
    root: &Path,
    deadline: Option<std::time::Instant>,
) -> std::io::Result<FolderSize> {
    walk_folder(root, deadline, true)
}

/// Counts files without reading each file's size unless `bytes` is set: the count before
/// every backup only needs the number.
fn walk_folder(
    root: &Path,
    deadline: Option<std::time::Instant>,
    bytes: bool,
) -> std::io::Result<FolderSize> {
    let mut size = FolderSize {
        bytes: 0,
        files: 0,
        complete: true,
    };
    let mut dirs = vec![root.to_path_buf()];
    let mut first = true;
    // Checked per entry too: one folder can hold millions of files.
    let past_deadline = || deadline.is_some_and(|d| std::time::Instant::now() >= d);
    'walk: while let Some(dir) = dirs.pop() {
        let entries = match std::fs::read_dir(&dir) {
            Ok(e) => e,
            Err(err) if first => return Err(err),
            Err(_) => continue,
        };
        first = false;
        for entry in entries.flatten() {
            if past_deadline() {
                size.complete = false;
                break 'walk;
            }
            match entry.file_type() {
                Ok(ft) if ft.is_dir() => dirs.push(entry.path()),
                Ok(ft) if ft.is_file() => {
                    size.files += 1;
                    if bytes {
                        size.bytes += entry.metadata().map_or(0, |m| m.len());
                    }
                }
                _ => {}
            }
        }
    }
    Ok(size)
}

/// Folders (keys) that lost more than 30% of their files, and at least 50, since last time.
/// Folders without a previous count are new and never warned about.
fn shrunk_folders(previous: &HashMap<String, u64>, now: &HashMap<String, u64>) -> Vec<String> {
    let mut shrunk: Vec<String> = now
        .iter()
        .filter(|(key, &n)| {
            previous
                .get(*key)
                .is_some_and(|&p| p >= n + 50 && n * 10 < p * 7)
        })
        .map(|(key, _)| key.clone())
        .collect();
    shrunk.sort();
    shrunk
}

/// Counts to store: this run's, plus the old count of any folder still in the backup set but
/// missing right now (e.g. a disk that isn't plugged in), so it is still compared when it returns.
fn next_counts(
    previous: &HashMap<String, u64>,
    mut now: HashMap<String, u64>,
    sources: &[BackupSource],
) -> HashMap<String, u64> {
    for source in sources {
        if let Some(&n) = previous.get(&source.path) {
            now.entry(source.path.clone()).or_insert(n);
        }
    }
    now
}

async fn apply_retention(
    restic: &Restic,
    repo_path: &Path,
    passphrase: &str,
    retention: &RetentionPolicy,
) -> anyhow::Result<()> {
    let args = retention.to_forget_args();
    restic.forget_prune(repo_path, passphrase, &args).await
}

/// Under 10% free space left.
fn drive_almost_full(mount: &Path) -> bool {
    crate::usb::disk_space_for_mount(mount)
        .is_some_and(|(free, total)| total > 0 && free < total / 10)
}

/// The newest backups that "make room" never deletes.
const KEEP_NEWEST: usize = 3;

/// This computer's backups (the ones retention may delete), in restic's order: oldest first.
fn own_snapshots<'a>(snapshots: &'a [SnapshotInfo], host: &str) -> Vec<&'a SnapshotInfo> {
    snapshots
        .iter()
        .filter(|s| {
            s.hostname
                .as_deref()
                .is_some_and(|h| crate::restic::same_host(h, host))
        })
        .collect()
}

/// Keep-last values that delete one backup per step: count-1, count-2, ... down to `KEEP_NEWEST`.
fn keep_last_steps(count: usize) -> impl Iterator<Item = usize> {
    (KEEP_NEWEST..count).rev()
}

/// Deletes the oldest backups one at a time (keep-last n-1, n-2, ...) until the drive has
/// 10% free again or only the newest `KEEP_NEWEST` are left. Restic decides what is oldest,
/// by real time. Returns the date (YYYY-MM-DD) of the oldest backup left, if any were deleted.
async fn make_room(
    restic: &Restic,
    repo_path: &Path,
    passphrase: &str,
    mount: &Path,
) -> Option<String> {
    let snapshots = match restic.snapshots(repo_path, passphrase).await {
        Ok(s) => s,
        Err(err) => {
            warn!("make room: listing backups failed: {}", Redact::new(err));
            return None;
        }
    };
    let count = own_snapshots(&snapshots, &restic.host).len();
    let mut removed = false;
    for keep in keep_last_steps(count) {
        let args = [format!("--keep-last={keep}")];
        if let Err(err) = restic.forget_prune(repo_path, passphrase, &args).await {
            warn!("make room: delete failed: {}", Redact::new(err));
            break;
        }
        removed = true;
        if !drive_almost_full(mount) {
            break;
        }
    }
    if !removed {
        return None;
    }
    let left = match restic.snapshots(repo_path, passphrase).await {
        Ok(s) => s,
        Err(err) => {
            warn!("make room: listing backups failed: {}", Redact::new(err));
            return None;
        }
    };
    own_snapshots(&left, &restic.host)
        .first()
        .map(|s| s.time.chars().take(10).collect())
}

#[derive(Debug, serde::Deserialize)]
pub(crate) struct ConfirmChangesRequest {
    drive_id: String,
}

/// `POST /v1/drives/confirm-changes`, "Everything is fine" on a held backup: cleanup may delete
/// old versions again. Only clears a flag, so it works with the drive unplugged and while a
/// backup runs.
pub(crate) async fn confirm_changes(
    axum::extract::State(state): axum::extract::State<SharedState>,
    axum::Json(req): axum::Json<ConfirmChangesRequest>,
) -> Result<axum::Json<serde_json::Value>, (axum::http::StatusCode, String)> {
    use axum::http::StatusCode;
    let mut guard = state.write().await;
    if guard.update_hold {
        return Err(crate::ipc::updating());
    }
    let Some(drive) = guard.config.trusted_drives.get_mut(&req.drive_id) else {
        return Err((StatusCode::BAD_REQUEST, t("this_drive_isn_t_set_up_in_aeg")));
    };
    drive.options.cleanup_hold = false;
    guard.config.save().map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            t("couldn_t_save_settings_check_f"),
        )
    })?;
    Ok(axum::Json(serde_json::json!({ "status": "confirmed" })))
}

/// `POST /v1/backup/cancel`, Stop on a backing-up card: the backup ends and its card goes back
/// to how it was. Refused while old versions are cleaned up or the backup is checked: cleanup
/// can't be stopped halfway, and both end soon.
pub(crate) async fn cancel_backup(
    axum::extract::State(state): axum::extract::State<SharedState>,
    axum::Json(req): axum::Json<ConfirmChangesRequest>,
) -> Result<axum::http::StatusCode, (axum::http::StatusCode, String)> {
    use axum::http::StatusCode;
    let mut guard = state.write().await;
    if guard.update_hold {
        return Err(crate::ipc::updating());
    }
    let Some(cancel) = guard
        .running_cancel_tokens
        .get(&req.drive_id)
        .filter(|_| guard.running_drive_ids.contains(&req.drive_id))
        .cloned()
    else {
        return Err((StatusCode::BAD_REQUEST, t("no_backup_running_to_stop")));
    };
    let finishing = guard.last_runs.get(&req.drive_id).is_some_and(|run| {
        run.finished_epoch.is_none() && !matches!(run.phase, RunPhase::BackingUp)
    });
    if finishing {
        return Err((StatusCode::CONFLICT, t("backup_almost_done_cant_stop")));
    }
    guard.stopped_backups.insert(req.drive_id, now_epoch());
    cancel.cancel();
    Ok(StatusCode::NO_CONTENT)
}

async fn update_repo_id(state: &SharedState, drive_id: &str, repo_id: &str) -> anyhow::Result<()> {
    let mut guard = state.write().await;
    if let Some(drive) = guard.config.trusted_drives.get_mut(drive_id) {
        drive.repository_id = Some(repo_id.to_string());
        guard.config.save()?;
    }
    Ok(())
}

async fn set_phase(
    state: &SharedState,
    drive_id: &str,
    phase: RunPhase,
    status: RunStatus,
    message: &str,
    started_epoch: u64,
    snapshot_id: Option<String>,
) {
    state.write().await.record_run(RunResult {
        drive_id: Some(drive_id.to_string()),
        status,
        phase,
        started_epoch,
        finished_epoch: None,
        message: message.to_string(),
        interrupted: false,
        snapshot_id,
        repository_id: None,
        data_added: None,
        files_processed: None,
        drive_almost_full: false,
        code: None,
        extra: Default::default(),
    });
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    #[test]
    fn own_snapshots_match_dot_local_names() {
        let snap = |host: &str| SnapshotInfo {
            id: "ab".into(),
            time: "2026-01-01T10:00:00Z".into(),
            hostname: Some(host.into()),
            tags: None,
            paths: vec![],
        };
        let all = [snap("Foo"), snap("foo.local"), snap("Bar"), snap("Foo.lan")];
        assert_eq!(own_snapshots(&all, "FOO").len(), 2);
        assert_eq!(own_snapshots(&all, "Bar.local").len(), 1);
    }

    #[test]
    fn one_backup_at_a_time_per_drive() {
        let a = drive_turn(Path::new("/media/test-turn-a"));
        let _held = a.clone().try_lock_owned().unwrap();
        assert!(drive_turn(Path::new("/media/test-turn-a"))
            .try_lock_owned()
            .is_err());
        assert!(drive_turn(Path::new("/media/test-turn-b"))
            .try_lock_owned()
            .is_ok());
    }

    use super::*;

    #[test]
    fn continued_backup_still_gets_its_first_restore_check() {
        let mut config: crate::config::AgentConfig = Default::default();
        // As setup stores a backup continued from the drive: when it was last backed up, no ID.
        let continued: TrustedDrive = serde_json::from_value(serde_json::json!({
            "drive_id": "d", "label": "Firma", "repository_path": "repo",
            "repository_id": null, "last_seen_epoch": null,
            "last_backup_epoch": 1_796_000_000u64,
        }))
        .unwrap();
        config.trusted_drives.insert("d".into(), continued);
        assert!(first_backup_here(config.trusted_drives.get("d")));
        // A run that made no backup here leaves the check for the next one.
        config.update_last_backup("d", 1_796_000_100, None);
        assert!(first_backup_here(config.trusted_drives.get("d")));
        config.update_last_backup("d", 1_796_000_200, Some("ab12".into()));
        assert!(!first_backup_here(config.trusted_drives.get("d")));
        config.update_last_backup("d", 1_796_000_300, None);
        assert!(!first_backup_here(config.trusted_drives.get("d")));
        assert!(!first_backup_here(None));
    }

    #[test]
    fn missing_folders_are_named_not_backed_up() {
        let dir = std::env::temp_dir();
        let src = |label: &str, path: &str| BackupSource {
            label: label.into(),
            path: path.into(),
        };
        let (found, missing) = split_sources(&[
            src("Temp", dir.to_str().unwrap()),
            src("Pictures", "/no/such/aegis/folder"),
        ]);
        assert_eq!(found, vec![dir]);
        assert_eq!(missing, vec!["Pictures".to_string()]);
    }

    #[test]
    fn warns_only_when_a_folder_lost_many_files() {
        let map = |v: &[(&str, u64)]| {
            v.iter()
                .map(|(k, n)| (k.to_string(), *n))
                .collect::<HashMap<_, _>>()
        };
        let previous = map(&[("big", 1000), ("edge", 1000), ("small", 60), ("same", 500)]);
        let now = map(&[
            ("big", 100),  // lost 90%
            ("edge", 700), // lost exactly 30%: not more than 30%
            ("small", 0),  // lost all 60: at least 50
            ("same", 500),
            ("new", 0),
        ]);
        assert_eq!(shrunk_folders(&previous, &now), ["big", "small"]);
        let few = map(&[("tiny", 40)]);
        assert!(shrunk_folders(&few, &map(&[("tiny", 0)])).is_empty());
    }

    #[test]
    fn counts_nested_files_without_following_symlinks() {
        let root = std::env::temp_dir().join(format!("aegis-count-files-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        for f in ["one", "a/two", "a/b/three"] {
            std::fs::write(root.join(f), "x").unwrap();
        }
        #[cfg(unix)]
        std::os::unix::fs::symlink(&root, root.join("a/b/loop")).unwrap();
        let count = count_files(&root);
        let _ = std::fs::remove_dir_all(&root);
        assert_eq!(count.unwrap(), 3);
    }

    #[test]
    fn measures_folder_without_following_symlinks_or_stopping_at_unreadable() {
        let base = std::env::temp_dir().join(format!("aegis-measure-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let root = base.join("folder");
        let outside = base.join("outside");
        std::fs::create_dir_all(root.join("a/b")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(root.join("one"), [0; 10]).unwrap();
        std::fs::write(root.join("a/two"), [0; 200]).unwrap();
        std::fs::write(root.join("a/b/three"), [0; 3000]).unwrap();
        std::fs::write(outside.join("big"), [0; 50_000]).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::os::unix::fs::symlink(&outside, root.join("a/out-dir")).unwrap();
            std::os::unix::fs::symlink(outside.join("big"), root.join("out-file")).unwrap();
            std::fs::create_dir(root.join("locked")).unwrap();
            std::fs::write(root.join("locked/secret"), [0; 7]).unwrap();
            std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o000))
                .unwrap();
        }
        // Root (a container, say) reads a 0o000 folder anyway; its file then counts.
        let (extra_bytes, extra_files) = match std::fs::read_dir(root.join("locked")) {
            Ok(_) => (7, 1),
            Err(_) => (0, 0),
        };
        let size = measure_folder(&root, None);
        let past = measure_folder(&root, Some(std::time::Instant::now()));
        let count = count_files(&root);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(root.join("locked"), std::fs::Permissions::from_mode(0o755))
                .unwrap();
        }
        let missing = measure_folder(&base.join("gone"), None);
        let _ = std::fs::remove_dir_all(&base);
        assert_eq!(
            size.unwrap(),
            FolderSize {
                bytes: 3210 + extra_bytes,
                files: 3 + extra_files,
                complete: true
            }
        );
        assert!(!past.unwrap().complete);
        assert_eq!(count.unwrap(), 3 + extra_files);
        assert!(missing.is_err());
    }

    #[test]
    fn missing_folder_keeps_its_count_removed_folder_drops_it() {
        let src = |path: &str| BackupSource {
            label: path.into(),
            path: path.into(),
        };
        let previous: HashMap<String, u64> = [
            ("here".into(), 10),
            ("unplugged".into(), 500),
            ("removed".into(), 7),
        ]
        .into();
        let now: HashMap<String, u64> = [("here".into(), 12)].into();
        let next = next_counts(&previous, now, &[src("here"), src("unplugged")]);
        assert_eq!(
            next,
            [("here".into(), 12), ("unplugged".into(), 500)].into()
        );
    }

    #[test]
    fn mass_change_when_many_files_changed() {
        // Previous 1000 files: more than 300 changed, and at least 200.
        assert!(!mass_change(Some(1000), 300, 1000));
        assert!(mass_change(Some(1000), 301, 1000));
        // 250 of 500 is 50%, but 199 files are too few.
        assert!(!mass_change(Some(500), 199, 500));
        assert!(mass_change(Some(500), 200, 500));
        // Previous 200: all 200 changed is more than 30% and enough files.
        assert!(mass_change(Some(200), 200, 200));
        assert!(!mass_change(Some(10_000), 3000, 10_000));
        assert!(mass_change(Some(10_000), 3001, 10_000));
    }

    #[test]
    fn mass_change_when_many_files_disappeared() {
        assert!(!mass_change(Some(1000), 0, 700));
        assert!(mass_change(Some(1000), 0, 699));
        assert!(!mass_change(Some(500), 0, 301));
        assert!(mass_change(Some(500), 0, 300));
        // More files than before is never a mass change.
        assert!(!mass_change(Some(1000), 0, 5000));
    }

    #[test]
    fn first_backup_or_unknown_count_never_holds() {
        assert!(!mass_change(None, 0, 0));
        assert!(!mass_change(None, 1_000_000, 0));
        assert!(!mass_change(Some(0), 0, 1_000_000));
    }

    #[test]
    fn missing_folder_neither_holds_nor_lowers_the_count() {
        let summary = |files, changed| crate::restic::BackupSummary {
            snapshot_id: None,
            data_added: None,
            files_processed: Some(files),
            files_changed: Some(changed),
            incomplete: false,
        };
        let mut o = BackupOptions {
            last_file_count: Some(1000),
            ..BackupOptions::default()
        };
        // A disk with most of the files isn't plugged in: 1000 -> 100 files.
        assert!(!note_run(&mut o, &summary(100, 0), true));
        assert!(!o.cleanup_hold);
        assert_eq!(o.last_file_count, Some(1000));
        // The same drop with every folder found is a mass change.
        assert!(note_run(&mut o, &summary(100, 0), false));
        assert!(o.cleanup_hold);
        assert_eq!(o.last_file_count, Some(100));
    }

    #[test]
    fn hold_keeps_every_old_version() {
        let mut options = BackupOptions::default();
        assert!(options.delete_oldest_when_full && options.retention.enabled);
        assert!(make_room_allowed(&options, true).unwrap());
        assert!(may_thin(&options.retention, false));

        options.cleanup_hold = true;
        assert!(!may_thin(&options.retention, true));
        assert!(
            !make_room_allowed(&options, false).unwrap(),
            "not full: backs up"
        );
        let stop = make_room_allowed(&options, true).unwrap_err();
        assert_eq!(
            failure(&stop, false),
            (codes::HELD_DRIVE_FULL, "kept_old_versions_drive_full")
        );
        assert_ne!(
            t("kept_old_versions_drive_full"),
            "kept_old_versions_drive_full"
        );
    }

    #[tokio::test]
    async fn confirm_refused_while_updating_or_for_unknown_backup() {
        let state: SharedState = Arc::new(tokio::sync::RwLock::new(
            crate::state::AgentRuntimeState::new(crate::config::AgentConfig::default(), None),
        ));
        let confirm = || {
            confirm_changes(
                axum::extract::State(state.clone()),
                axum::Json(ConfirmChangesRequest {
                    drive_id: "nope".into(),
                }),
            )
        };
        let unknown = confirm().await.unwrap_err();
        assert_eq!(unknown.0, axum::http::StatusCode::BAD_REQUEST);
        state.write().await.update_hold = true;
        assert_eq!(confirm().await.unwrap_err(), crate::ipc::updating());
    }

    #[test]
    fn make_room_never_goes_below_three_newest() {
        let steps = |n| keep_last_steps(n).collect::<Vec<_>>();
        assert!(steps(2).is_empty());
        assert!(steps(3).is_empty());
        assert_eq!(steps(4), [3]);
        assert_eq!(steps(6), [5, 4, 3]);
    }

    #[tokio::test]
    async fn last_run_names_its_backup() {
        let state: SharedState = Arc::new(tokio::sync::RwLock::new(
            crate::state::AgentRuntimeState::new(crate::config::AgentConfig::default(), None),
        ));
        let _ = run_backup(
            state.clone(),
            "drive-x".into(),
            std::env::temp_dir().join("aegis-lastrun-id"),
            "pw".into(),
        )
        .await;
        let run = state.read().await.last_run.clone().unwrap();
        assert_eq!(run.drive_id.as_deref(), Some("drive-x"));
    }

    #[test]
    fn run_result_without_drive_id_loads_as_null() {
        let mut v = serde_json::to_value(RunResult {
            status: RunStatus::Failed,
            phase: RunPhase::Completed,
            started_epoch: 1,
            finished_epoch: None,
            message: String::new(),
            interrupted: false,
            snapshot_id: None,
            repository_id: None,
            data_added: None,
            files_processed: None,
            drive_almost_full: false,
            drive_id: Some("x".into()),
            code: None,
            extra: Default::default(),
        })
        .unwrap();
        v.as_object_mut().unwrap().remove("drive_id");
        let run: RunResult = serde_json::from_value(v).unwrap();
        assert_eq!(run.drive_id, None);
    }

    fn new_state() -> SharedState {
        Arc::new(tokio::sync::RwLock::new(
            crate::state::AgentRuntimeState::new(crate::config::AgentConfig::default(), None),
        ))
    }

    fn finished(drive: &str, status: RunStatus, code: Option<&str>) -> RunResult {
        RunResult {
            drive_id: Some(drive.into()),
            status,
            phase: RunPhase::Completed,
            started_epoch: 1,
            finished_epoch: Some(2),
            message: String::new(),
            interrupted: false,
            snapshot_id: None,
            repository_id: None,
            data_added: None,
            files_processed: None,
            drive_almost_full: false,
            code: code.map(str::to_string),
            extra: Default::default(),
        }
    }

    #[tokio::test]
    async fn each_backup_keeps_its_own_last_run() {
        let state = new_state();
        // Backup a fails (no such backup here); then b, on the same drive, succeeds.
        let mount = std::env::temp_dir().join("aegis-two-runs");
        assert!(run_backup(state.clone(), "a".into(), mount, "pw".into())
            .await
            .is_err());
        state
            .write()
            .await
            .record_run(finished("b", RunStatus::Success, None));
        let guard = state.read().await;
        let a = &guard.last_runs["a"];
        assert_eq!(a.status, RunStatus::Failed);
        assert!(a.code.is_some(), "a failed run says what went wrong");
        assert_eq!(guard.last_runs["b"].status, RunStatus::Success);
        assert_eq!(
            guard.last_run.as_ref().unwrap().drive_id.as_deref(),
            Some("b")
        );
    }

    #[test]
    fn only_the_cancel_itself_counts_as_stopped() {
        let err = |s: &str| anyhow::anyhow!(s.to_string());
        assert!(stopped_by_cancel(&err(crate::restic::BACKUP_CANCELLED)));
        assert!(stopped_by_cancel(
            &err(crate::restic::BACKUP_CANCELLED).context("backup")
        ));
        assert!(!stopped_by_cancel(&err(crate::restic::DRIVE_FULL)));
        assert!(!stopped_by_cancel(&err(crate::restic::WRONG_PASSPHRASE)));
    }

    #[test]
    fn failures_get_their_code() {
        let code = |e: anyhow::Error| failure(&e, false).0;
        let err = |s: &str| anyhow::anyhow!(s.to_string());
        assert_eq!(
            code(err(crate::restic::DRIVE_READ_ONLY)),
            codes::DRIVE_READ_ONLY
        );
        assert_eq!(code(err(crate::restic::DRIVE_FULL)), codes::DRIVE_FULL);
        assert_eq!(
            code(err(crate::restic::WRONG_PASSPHRASE)),
            codes::WRONG_PASSPHRASE
        );
        assert_eq!(code(err(NO_FOLDERS)), codes::FOLDERS_NOT_FOUND);
        assert_eq!(
            code(err("restic not found in PATH").context("resolve restic")),
            codes::ENGINE_MISSING
        );
        assert_eq!(code(err("restic failed: boom")), codes::FAILED);
        assert_eq!(failure(&err("x"), true).0, codes::UNPLUGGED);
    }

    #[tokio::test]
    async fn a_real_failure_clears_only_that_drives_stop() {
        let state = new_state();
        let mut guard = state.write().await;
        guard.stopped_backups.insert("a".into(), 1);
        guard.stopped_backups.insert("b".into(), 1);
        record_failure(
            &mut guard,
            "a",
            finished("a", RunStatus::Failed, Some(codes::DRIVE_FULL)),
        );
        assert_eq!(guard.stopped_backups.keys().collect::<Vec<_>>(), ["b"]);
        assert_eq!(guard.last_runs["a"].status, RunStatus::Failed);
        // A drive that was never stopped leaves the others' stops alone.
        record_failure(&mut guard, "c", finished("c", RunStatus::Failed, None));
        assert_eq!(guard.stopped_backups.keys().collect::<Vec<_>>(), ["b"]);
    }

    #[tokio::test]
    async fn cancel_stops_only_that_backup() {
        let state = new_state();
        let (a, b) = (CancellationToken::new(), CancellationToken::new());
        {
            let mut guard = state.write().await;
            for (id, token) in [("a", &a), ("b", &b)] {
                guard.running_drive_ids.insert(id.into());
                guard.running_cancel_tokens.insert(id.into(), token.clone());
            }
            // b is already cleaning up old versions.
            let mut pruning = finished("b", RunStatus::Partial, None);
            pruning.phase = RunPhase::Pruning;
            pruning.finished_epoch = None;
            guard.record_run(pruning);
        }
        let cancel = |id: &str| {
            cancel_backup(
                axum::extract::State(state.clone()),
                axum::Json(ConfirmChangesRequest {
                    drive_id: id.into(),
                }),
            )
        };
        assert_eq!(
            cancel("a").await.unwrap(),
            axum::http::StatusCode::NO_CONTENT
        );
        assert!(a.is_cancelled() && !b.is_cancelled());
        assert!(state.read().await.stopped_backups.contains_key("a"));
        let refused = cancel("b").await.unwrap_err();
        assert_eq!(refused.0, axum::http::StatusCode::CONFLICT);
        assert!(!b.is_cancelled(), "cleanup is never stopped halfway");
        let unknown = cancel("nope").await.unwrap_err();
        assert_eq!(unknown.0, axum::http::StatusCode::BAD_REQUEST);
        state.write().await.update_hold = true;
        assert_eq!(cancel("a").await.unwrap_err(), crate::ipc::updating());

        // The stopped backup's card goes back to its run before.
        let before = finished("a", RunStatus::Failed, Some(codes::DRIVE_FULL));
        assert!(undo_stopped(&state, "a", Some(before)).await);
        let guard = state.read().await;
        assert_eq!(
            guard.last_runs["a"].code.as_deref(),
            Some(codes::DRIVE_FULL)
        );
        drop(guard);
        assert!(!undo_stopped(&state, "b", None).await, "b wasn't stopped");
    }

    #[tokio::test]
    async fn stopped_latest_run_hands_latest_to_the_most_recent_other() {
        let run = |drive: &str, started: u64, ended: Option<u64>| {
            let mut r = finished(drive, RunStatus::Success, None);
            r.started_epoch = started;
            r.finished_epoch = ended;
            r
        };
        async fn latest(state: &SharedState) -> Option<String> {
            let guard = state.read().await;
            guard.last_run.as_ref().and_then(|r| r.drive_id.clone())
        }
        // b finished at 20; c started at 10 and finished at 30; a's first run is the latest.
        let state = new_state();
        {
            let mut guard = state.write().await;
            guard.record_run(run("b", 5, Some(20)));
            guard.record_run(run("c", 10, Some(30)));
            guard.record_run(run("a", 40, None));
            guard.stopped_backups.insert("a".into(), 41);
        }
        assert!(undo_stopped(&state, "a", None).await);
        assert_eq!(latest(&state).await.as_deref(), Some("c"));
        assert!(!state.read().await.last_runs.contains_key("a"));

        // A run still going counts from its start: b started at 35, after c finished.
        let state = new_state();
        {
            let mut guard = state.write().await;
            guard.record_run(run("c", 10, Some(30)));
            guard.record_run(run("b", 35, None));
            guard.record_run(run("a", 40, None));
            guard.stopped_backups.insert("a".into(), 41);
        }
        assert!(undo_stopped(&state, "a", None).await);
        assert_eq!(latest(&state).await.as_deref(), Some("b"));

        // With a run before, that run is the latest again, even if another backup's is newer.
        let state = new_state();
        {
            let mut guard = state.write().await;
            guard.record_run(run("c", 10, Some(30)));
            guard.record_run(run("a", 40, None));
            guard.stopped_backups.insert("a".into(), 41);
        }
        assert!(undo_stopped(&state, "a", Some(run("a", 1, Some(2)))).await);
        let guard = state.read().await;
        let last = guard.last_run.as_ref().unwrap();
        assert_eq!(
            (last.drive_id.as_deref(), last.started_epoch),
            (Some("a"), 1)
        );
        drop(guard);

        // No other backup has a run: no latest run.
        let state = new_state();
        {
            let mut guard = state.write().await;
            guard.record_run(run("a", 40, None));
            guard.stopped_backups.insert("a".into(), 41);
        }
        assert!(undo_stopped(&state, "a", None).await);
        assert_eq!(latest(&state).await, None);

        // The latest run is another backup's: it stays, even if an older one exists.
        let state = new_state();
        {
            let mut guard = state.write().await;
            guard.record_run(run("c", 10, Some(30)));
            guard.record_run(run("a", 40, None));
            guard.record_run(run("b", 5, Some(20)));
            guard.stopped_backups.insert("a".into(), 41);
        }
        assert!(undo_stopped(&state, "a", None).await);
        assert_eq!(latest(&state).await.as_deref(), Some("b"));
    }
}

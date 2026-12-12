use super::*;

#[derive(Debug, Deserialize)]
pub(super) struct SnapshotsRequest {
    drive_id: String,
    passphrase: Option<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct SnapshotsResponse {
    snapshots: Vec<crate::restic::SnapshotInfo>,
}

#[derive(Debug, Deserialize)]
pub(super) struct SnapshotStatsRequest {
    drive_id: String,
    snapshot_id: String,
    /// Count only the files under these folders (browse `entries[].path`); empty: the whole backup.
    #[serde(default)]
    paths: Vec<String>,
    passphrase: Option<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct SnapshotStatsResponse {
    total_size: u64,
    total_file_count: u64,
}

#[derive(Debug, Deserialize)]
pub(super) struct BrowseRequest {
    drive_id: String,
    snapshot_id: String,
    /// Snapshot-internal path to list; absent/empty lists the backup's top-level folders.
    path: Option<String>,
    passphrase: Option<String>,
}

#[derive(Debug, Serialize)]
pub(super) struct BrowseResponse {
    entries: Vec<crate::restic::BrowseEntry>,
}

#[derive(Debug, Deserialize)]
pub(super) struct RestoreRequest {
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
pub(super) struct RestoreResponse {
    status: String,
    /// Where the files went.
    target_path: String,
}

#[derive(Debug, Serialize)]
pub(super) struct RestoreTestResponse {
    /// None: nothing was compared; `skipped` says why.
    result: Option<RestoreTest>,
    /// "no_files" (the backup holds none), "changed" (every original changed since the
    /// backup) or "stopped" (unplugged or stopped).
    #[serde(skip_serializing_if = "Option::is_none")]
    skipped: Option<&'static str>,
}

/// "Check that restore works" (restore_test.rs); answers when the check is done.
pub(super) async fn test_restore(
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

pub(super) fn being_checked() -> (StatusCode, String) {
    (
        StatusCode::CONFLICT,
        crate::i18n::t("wait_until_the_check_finishes"),
    )
}

#[derive(Debug, Serialize)]
pub(super) struct ThoroughCheckResponse {
    /// "ok", "problem" (some of the backup can't be read back) or "stopped" (unplugged).
    outcome: &'static str,
}

/// Reads every file of one backup now. Refused while that backup backs up, restores or is
/// checked. Nothing is stored: the answer is the result.
pub(super) async fn check_thoroughly(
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

pub(super) async fn list_snapshots(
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

pub(super) async fn snapshot_stats(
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

pub(super) async fn browse_snapshot(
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

pub(super) async fn restore_snapshot(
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
pub(super) async fn cancel_restore(State(state): State<SharedState>) -> StatusCode {
    if let Some(cancel) = state.read().await.restore_cancel_token.as_ref() {
        cancel.cancel();
    }
    StatusCode::NO_CONTENT
}

#[cfg(test)]
mod tests {
    #[tokio::test]
    async fn thorough_check_is_refused_while_its_backup_is_busy() {
        use super::*;
        use crate::ipc::tests::two_backups;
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
        use crate::ipc::tests::two_backups;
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
}

use super::*;

#[derive(Debug, Deserialize)]
pub(super) struct DiscontinueDriveRequest {
    drive_id: String,
    /// User must type the drive label to confirm, e.g. "backup-abc123"
    confirm_label: String,
    /// If true and the drive is currently connected, unmount and securely wipe it (overwrite with zeros).
    #[serde(default)]
    wipe: bool,
}
#[derive(Debug, Deserialize)]
pub(super) struct EjectRequest {
    mount_path: String,
    /// Also report the result as a desktop notification (eject from the tray menu).
    #[serde(default)]
    notify: bool,
}

#[derive(Debug, Deserialize)]
pub(super) struct MountRequest {
    devnode: String,
}

#[derive(Debug, Serialize)]
pub(super) struct MountResponse {
    mount_path: String,
}

#[derive(Debug, Deserialize)]
pub(super) struct UpdateDriveRequest {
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
/// A `label` sent by the UI is ignored (unknown fields are skipped): disk volume label is
/// always aegis-xxxxxxxx; in-app name is stored in the marker on the drive.
pub(super) struct FormatRequest {
    devnode: String,
}

#[derive(Debug, Serialize)]
pub(super) struct FormatResponse {
    status: String,
}

/// Deletes one backup from the plugged-in drive (its files too); other backups on the drive stay.
pub(super) async fn delete_backup(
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

pub(super) async fn discontinue_drive(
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

pub(super) async fn update_drive(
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

pub(super) async fn mount_drive(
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

pub(super) async fn format_drive(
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

pub(super) async fn eject_drive(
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

#[cfg(test)]
mod tests {
    use crate::ipc::tests::two_backups;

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

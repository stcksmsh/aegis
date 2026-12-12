use super::*;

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
pub(super) struct SetupDriveRequest {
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
pub(super) struct SetupDriveResponse {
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
pub(super) struct PreviousComputer {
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

pub(super) async fn setup_drive(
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

#[cfg(test)]
mod tests {
    use crate::ipc::tests::two_backups;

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
}

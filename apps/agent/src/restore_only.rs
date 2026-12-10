//! Backups made on another computer, opened here only to get files back
//! (`AgentConfig::restore_drives`). Nothing is written to the drive or to this computer's disk:
//! the entry lives in memory while the drive stays plugged in, and its passphrase is never
//! saved (the app keeps it for that backup only).

use crate::config::{BackupOptions, TrustedDrive};
use crate::drive::{DriveMarker, InstanceMeta};
use crate::state::{AgentRuntimeState, SharedState};
use std::path::Path;

/// Remembers the backup `meta` (its passphrase already checked) as restorable and returns its
/// id. A backup this computer already backs up to stays as it is.
pub(crate) async fn open(
    state: &SharedState,
    mount_path: &Path,
    marker: &DriveMarker,
    meta: InstanceMeta,
    repo_id: &str,
) -> String {
    let id = meta.instance_id.clone();
    let mut guard = state.write().await;
    if guard.config.trusted_drives.contains_key(&id) {
        return id;
    }
    // Like any setup, this names the drive in use; it is connected but not trusted here.
    let mount_str = mount_path.to_string_lossy().to_string();
    let status = &mut guard.drive_status;
    if status.mount_path.as_deref() != Some(mount_str.as_str()) {
        status.clear_drive();
        status.mount_path = Some(mount_str);
        status.devnode = crate::usb::resolve_device_for_mount(mount_path)
            .map(|d| d.to_string_lossy().to_string());
    }
    status.connected = true;
    let entry = TrustedDrive {
        drive_id: marker.drive_id.clone(),
        label: None,
        repository_path: meta.repo_path,
        repository_id: Some(repo_id.to_string()),
        last_seen_epoch: None,
        last_backup_epoch: None,
        last_backup_snapshot_id: None,
        backup_sources: None,
        file_counts: Default::default(),
        restore_test: None,
        // Never backed up to, and its passphrase is never saved.
        options: BackupOptions {
            auto_backup_on_insert: false,
            remember_passphrase: false,
            ..Default::default()
        },
        recovery_key_id: None,
        extra: Default::default(),
    };
    guard.config.restore_drives.insert(id.clone(), entry);
    guard.drive_status.unknown_backups = crate::usb::unknown_backups(&guard.config, marker);
    id
}

/// The drive was unplugged: forget every backup opened only to get files back, and stop a
/// restore from one of them.
pub(crate) fn forget(state: &mut AgentRuntimeState) {
    let ids: Vec<String> = state.config.restore_drives.keys().cloned().collect();
    for id in ids {
        forget_one(state, &id);
    }
}

/// Forgets the backup `id` opened only to get files back and stops its restore or restore
/// check. False if no such backup is open.
pub(crate) fn forget_one(state: &mut AgentRuntimeState, id: &str) -> bool {
    if state.config.restore_drives.remove(id).is_none() {
        return false;
    }
    if state.restore_drive_id.as_deref() == Some(id) {
        state.restore_drive_id = None;
        if let Some(cancel) = state.restore_cancel_token.take() {
            cancel.cancel();
        }
    }
    if let Some(cancel) = state.restore_tests.remove(id) {
        cancel.cancel();
    }
    true
}

#[cfg(test)]
mod tests {
    use crate::config::{AgentConfig, TrustedDrive};

    fn entry() -> TrustedDrive {
        serde_json::from_value(serde_json::json!({
            "drive_id": "d1", "label": null, "repository_path": ".aegis/repo",
            "repository_id": null, "last_seen_epoch": null
        }))
        .unwrap()
    }

    #[test]
    fn unplugging_forgets_and_stops_its_restore() {
        let mut state = crate::state::AgentRuntimeState::new(AgentConfig::default(), None);
        state.config.restore_drives.insert("a1".into(), entry());
        let cancel = tokio_util::sync::CancellationToken::new();
        state.restore_drive_id = Some("a1".into());
        state.restore_cancel_token = Some(cancel.clone());
        super::forget(&mut state);
        assert!(state.config.restore_drives.is_empty());
        assert!(cancel.is_cancelled() && state.restore_drive_id.is_none());
    }

    #[test]
    fn forgetting_one_leaves_the_others() {
        let mut state = crate::state::AgentRuntimeState::new(AgentConfig::default(), None);
        state.config.restore_drives.insert("a1".into(), entry());
        state.config.restore_drives.insert("a2".into(), entry());
        let check = tokio_util::sync::CancellationToken::new();
        state.restore_tests.insert("a1".into(), check.clone());
        assert!(super::forget_one(&mut state, "a1"));
        assert!(check.is_cancelled() && state.restore_tests.is_empty());
        assert!(state.config.restore_drives.contains_key("a2"));
        assert!(!super::forget_one(&mut state, "a1"), "already gone");
    }

    #[test]
    fn a_restart_forgets_it() {
        let mut config = AgentConfig::default();
        config.restore_drives.insert("a1".into(), entry());
        let saved = serde_json::to_string(&config).unwrap();
        assert!(!saved.contains("restore_drives"), "never written to disk");
        let loaded: AgentConfig = serde_json::from_str(&saved).unwrap();
        assert!(loaded.restore_drives.is_empty());
    }
}

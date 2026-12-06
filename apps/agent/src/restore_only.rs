//! Backups made on another computer, opened here only to get files back
//! (`AgentConfig::restore_drives`). Nothing is written to the drive; the entry lives in this
//! computer's settings, where only restore looks for it.

use crate::config::TrustedDrive;
use crate::drive::{DriveMarker, InstanceMeta};
use crate::keychain;
use crate::logging::Redact;
use crate::state::SharedState;
use axum::http::StatusCode;
use tracing::error;

/// Remembers the backup `meta` (its passphrase already checked) as restorable and returns its
/// id. A backup this computer already backs up to stays as it is.
pub(crate) async fn open(
    state: &SharedState,
    marker: &DriveMarker,
    meta: InstanceMeta,
    repo_id: &str,
    passphrase: &str,
) -> Result<String, (StatusCode, String)> {
    let id = meta.instance_id.clone();
    let mut guard = state.write().await;
    if guard.config.trusted_drives.contains_key(&id) {
        return Ok(id);
    }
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
        extra: Default::default(),
    };
    guard.config.restore_drives.insert(id.clone(), entry);
    guard.config.save().map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("couldn_t_save_settings_check_f"),
        )
    })?;
    // Same rule as any backup: kept only where the user chose to remember passphrases.
    if guard.config.remember_passphrase {
        if let Err(err) = keychain::store_passphrase(&id, passphrase) {
            error!("Keychain store failed: {}", Redact::new(err));
        }
    }
    Ok(id)
}

//! Recovery passphrase and passphrase change: extra keys of a backup (docs/ipc.md). A new
//! key is always added and checked before an old one is removed.

use crate::config::TrustedDrive;
use crate::ipc::{ensure_mounted_drive, in_use, resolve_passphrase, restic_err, updating};
use crate::keychain;
use crate::restic::Restic;
use crate::state::SharedState;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Setup's rule for a passphrase the user picks (the app checks it as they type).
const MIN_PASSPHRASE_CHARS: usize = 8;

/// What a passphrase change or a new recovery passphrase needs before it starts: a normal
/// backup (not one opened only to get files back) on the plugged-in drive, the passphrase that
/// opens it, and the backup to itself. Holds the backup like a running backup does (no other
/// run of the backup engine on it) until the returned guard is dropped. A `new` passphrase
/// equal to the current one is refused.
async fn take_for_key_change(
    state: &SharedState,
    drive_id: &str,
    passphrase: Option<String>,
    new: Option<&str>,
) -> Result<(TrustedDrive, PathBuf, String, Restic, KeyChangeGuard), (StatusCode, String)> {
    let config = { state.read().await.config.clone() };
    let drive = config
        .trusted_drives
        .get(drive_id)
        .ok_or_else(|| {
            (
                StatusCode::BAD_REQUEST,
                crate::i18n::t("this_drive_isn_t_set_up_in_aeg"),
            )
        })?
        .clone();
    let mount = PathBuf::from(ensure_mounted_drive(state, drive_id).await?);
    let passphrase = resolve_passphrase(&config, drive_id, passphrase)?;
    if new == Some(passphrase.as_str()) {
        return Err((StatusCode::BAD_REQUEST, "same_passphrase".to_string()));
    }
    let mut guard = state.write().await;
    if guard.update_hold {
        return Err(updating());
    }
    if guard.backup_in_use(drive_id) {
        return Err(in_use());
    }
    let restic = Restic::resolve(config.restic_path.as_deref()).map_err(|_| {
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("backup_engine_missing_please_r"),
        )
    })?;
    guard.running_drive_ids.insert(drive_id.to_string());
    let repo = mount.join(&drive.repository_path);
    let held = KeyChangeGuard(state.clone(), drive_id.to_string());
    Ok((drive, repo, passphrase, restic, held))
}

/// Lets the backup go again: `release` before answering, so the next request finds it free;
/// dropped without it (error or panic), it lets go shortly after.
struct KeyChangeGuard(SharedState, String);

impl KeyChangeGuard {
    async fn release(mut self) {
        let id = std::mem::take(&mut self.1);
        self.0.write().await.running_drive_ids.remove(&id);
    }
}

impl Drop for KeyChangeGuard {
    fn drop(&mut self) {
        if self.1.is_empty() {
            return;
        }
        let (state, id) = (self.0.clone(), std::mem::take(&mut self.1));
        tokio::spawn(async move { state.write().await.running_drive_ids.remove(&id) });
    }
}

// No Debug: carries a passphrase.
#[derive(Deserialize)]
pub(crate) struct RecoveryPassphraseRequest {
    drive_id: String,
    /// A passphrase that opens the backup; without it, the remembered one.
    passphrase: Option<String>,
}

// No Debug: carries the new passphrase.
#[derive(Serialize)]
pub(crate) struct RecoveryPassphraseResponse {
    /// Shown once; Aegis never stores it.
    passphrase: String,
    /// This computer's earlier recovery passphrase no longer opens the backup.
    replaced: bool,
}

/// Makes a recovery passphrase: a second passphrase that opens the backup, checked before it
/// is returned. Replaces the one made earlier on this computer.
pub(crate) async fn recovery_passphrase(
    State(state): State<SharedState>,
    Json(req): Json<RecoveryPassphraseRequest>,
) -> Result<Json<RecoveryPassphraseResponse>, (StatusCode, String)> {
    let (drive, repo, passphrase, restic, held) =
        take_for_key_change(&state, &req.drive_id, req.passphrase, None).await?;
    let recovery = crate::passphrase::suggest();
    // In its own task, so the backup is let go and the config updated even if the app stops
    // waiting.
    let task_state = state.clone();
    let id = req.drive_id.clone();
    let made = tokio::spawn(async move {
        let made = async {
            let (key_id, replaced) = restic
                .replace_recovery(
                    &repo,
                    &passphrase,
                    &recovery,
                    drive.recovery_key_id.as_deref(),
                )
                .await?;
            let mut guard = task_state.write().await;
            if let Some(d) = guard.config.trusted_drives.get_mut(&id) {
                d.recovery_key_id = Some(key_id);
            }
            guard.config.save()?;
            anyhow::Ok((recovery, replaced))
        }
        .await;
        held.release().await;
        made
    })
    .await;
    match made {
        Ok(Ok((passphrase, replaced))) => {
            tracing::info!("recovery passphrase: made drive_id={}", req.drive_id);
            Ok(Json(RecoveryPassphraseResponse {
                passphrase,
                replaced,
            }))
        }
        Ok(Err(err)) => Err(restic_err(
            err,
            &crate::i18n::t("something_went_wrong_please_tr"),
        )),
        Err(_) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("something_went_wrong_please_tr"),
        )),
    }
}

// No Debug: carries passphrases.
#[derive(Deserialize)]
pub(crate) struct ChangePassphraseRequest {
    drive_id: String,
    /// The current passphrase; without it, the remembered one.
    passphrase: Option<String>,
    new_passphrase: String,
}

#[derive(Debug, Serialize)]
pub(crate) struct ChangePassphraseResponse {
    /// The current passphrase was this computer's recovery passphrase: it still opens the backup.
    recovery_kept: bool,
}

/// Changes a backup's passphrase: the new one is added and checked before the current one stops
/// working, so unplugging at any step leaves a passphrase the user knows. A remembered
/// passphrase is replaced in the keychain. The recovery passphrase is never removed here.
pub(crate) async fn change_passphrase(
    State(state): State<SharedState>,
    Json(req): Json<ChangePassphraseRequest>,
) -> Result<Json<ChangePassphraseResponse>, (StatusCode, String)> {
    let new = req.new_passphrase;
    if new.chars().count() < MIN_PASSPHRASE_CHARS {
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::tr(
                "passphrase_too_short",
                &[("n", &MIN_PASSPHRASE_CHARS.to_string())],
            ),
        ));
    }
    // restic reads one line for a new key: a line break would cut the passphrase short.
    if new.contains(['\n', '\r']) {
        return Err((StatusCode::BAD_REQUEST, "invalid_passphrase".to_string()));
    }
    let (drive, repo, current, restic, held) =
        take_for_key_change(&state, &req.drive_id, req.passphrase, Some(&new)).await?;
    let remembered = {
        let guard = state.read().await;
        drive.options.remember_passphrase && !guard.config.paranoid_mode
    };
    let id = req.drive_id.clone();
    let changed = tokio::spawn(async move {
        let changed = restic
            .change_passphrase(
                &repo,
                &current,
                &new,
                drive.recovery_key_id.as_deref(),
                || {
                    if remembered {
                        keychain::store_passphrase(&id, &new)?;
                    }
                    Ok(())
                },
            )
            .await;
        held.release().await;
        changed
    })
    .await;
    match changed {
        Ok(Ok(recovery_kept)) => {
            tracing::info!("passphrase changed: drive_id={}", req.drive_id);
            Ok(Json(ChangePassphraseResponse { recovery_kept }))
        }
        Ok(Err(err)) => Err(restic_err(
            err,
            &crate::i18n::t("something_went_wrong_please_tr"),
        )),
        Err(_) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("something_went_wrong_please_tr"),
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[tokio::test]
    async fn passphrase_change_is_refused_while_busy_updating_or_get_files_back_only() {
        let state: SharedState = std::sync::Arc::new(tokio::sync::RwLock::new(
            crate::state::AgentRuntimeState::new(two_backups(), None),
        ));
        {
            let mut g = state.write().await;
            let ro = g.config.trusted_drives.remove("d2").unwrap();
            g.config.restore_drives.insert("d2".into(), ro);
            g.drive_status.connected = true;
            g.drive_status.trusted = true;
            g.drive_status.instance_ids = vec!["d1".into()];
            g.drive_status.mount_path = Some(std::env::temp_dir().to_string_lossy().into());
        }
        let change = |id: &str, new: &str| {
            change_passphrase(
                State(state.clone()),
                Json(ChangePassphraseRequest {
                    drive_id: id.into(),
                    passphrase: Some("current words".into()),
                    new_passphrase: new.into(),
                }),
            )
        };
        let recovery = |id: &str| {
            recovery_passphrase(
                State(state.clone()),
                Json(RecoveryPassphraseRequest {
                    drive_id: id.into(),
                    passphrase: Some("current words".into()),
                }),
            )
        };
        fn code<T>(r: Result<T, (StatusCode, String)>) -> (StatusCode, String) {
            r.map(|_| ()).unwrap_err()
        }
        assert_eq!(
            code(change("d2", "new words here").await).0,
            StatusCode::BAD_REQUEST
        );
        assert_eq!(code(recovery("d2").await).0, StatusCode::BAD_REQUEST);
        let short = code(change("d1", "short").await);
        assert_eq!(short.0, StatusCode::BAD_REQUEST);
        assert!(short.1.contains('8'), "{}", short.1);
        let same = code(change("d1", "current words").await);
        assert_eq!(same.1, "same_passphrase");
        assert!(state.read().await.running_drive_ids.is_empty(), "let go");

        state.write().await.running_drive_ids.insert("d1".into());
        assert_eq!(code(change("d1", "new words here").await), in_use());
        assert_eq!(code(recovery("d1").await), in_use());
        state.write().await.running_drive_ids.clear();
        state.write().await.update_hold = true;
        assert_eq!(code(change("d1", "new words here").await), updating());
        assert_eq!(code(recovery("d1").await), updating());
    }
}

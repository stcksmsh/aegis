//! Recovery passphrase and passphrase change: extra keys of a backup (docs/ipc.md). A new
//! key is always added and checked before an old one is removed.

use crate::config::AgentConfig;
use crate::config::TrustedDrive;
use crate::ipc::{ensure_mounted_drive, in_use, restic_err, updating};
use crate::keychain;
use crate::restic::Restic;
use crate::state::SharedState;
use axum::extract::State;
use axum::http::StatusCode;
use axum::Json;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tracing::{info, warn};

pub(crate) fn resolve_passphrase(
    config: &crate::config::AgentConfig,
    drive_id: &str,
    provided: Option<String>,
) -> Result<String, (StatusCode, String)> {
    resolve_passphrase_key(config, drive_id, provided)
        .map_err(|(status, key)| (status, crate::i18n::t(key)))
}

/// `resolve_passphrase` with the locale key of the refusal instead of its text, for the routes
/// that answer with codes.
fn resolve_passphrase_key(
    config: &crate::config::AgentConfig,
    drive_id: &str,
    provided: Option<String>,
) -> Result<String, (StatusCode, &'static str)> {
    if let Some(pass) = provided {
        if pass.trim().is_empty() {
            return Err((StatusCode::BAD_REQUEST, "enter_your_passphrase"));
        }
        return Ok(pass);
    }
    let remember = config
        .trusted_drives
        .get(drive_id)
        .is_some_and(|d| d.options.remember_passphrase);
    if remember && !config.paranoid_mode {
        return keychain::get_passphrase(drive_id)
            .map_err(|_| {
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    "couldn_t_read_the_saved_passph",
                )
            })?
            .ok_or((StatusCode::BAD_REQUEST, "enter_your_passphrase"));
    }
    Err((StatusCode::BAD_REQUEST, "enter_your_passphrase"))
}

/// A passphrase the user typed that just opened a backup goes into the keychain when that
/// backup remembers its passphrase and none is saved: after a change on another computer the
/// first run with the old one forgot it (`forget_if_stale`) and needs the new one.
/// Never the recovery passphrase made on this computer.
pub(crate) async fn remember_typed(state: &SharedState, drive_id: &str, typed: Option<String>) {
    let Some(typed) = typed else { return };
    let config = { state.read().await.config.clone() };
    let Ok(mount) = ensure_mounted_drive(state, drive_id).await else {
        return;
    };
    let Ok(restic) = Restic::resolve(config.restic_path.as_deref()) else {
        return;
    };
    remember_typed_with(&restic, &config, drive_id, Path::new(&mount), &typed).await;
}

/// The saved passphrase stopped opening the backup (changed on another computer): forgotten,
/// so Aegis asks for the new one once and `remember_typed` saves it. Only a wrong passphrase
/// that came from the keychain: a typed one says nothing about the saved one, and any other
/// failure (unplugged, stopped, drive full) keeps it.
pub(crate) fn forget_if_stale(drive_id: &str, typed: bool, err: &anyhow::Error) {
    if typed || err.to_string() != crate::restic::WRONG_PASSPHRASE {
        return;
    }
    match keychain::delete_passphrase(drive_id) {
        Ok(()) => {
            info!("saved passphrase no longer opens the backup; forgotten drive_id={drive_id}")
        }
        Err(_) => warn!("keychain delete failed drive_id={drive_id}"),
    }
}

async fn remember_typed_with(
    restic: &Restic,
    config: &AgentConfig,
    drive_id: &str,
    mount: &Path,
    typed: &str,
) {
    let Some(drive) = config.trusted_drives.get(drive_id) else {
        return;
    };
    if !drive.options.remember_passphrase || config.paranoid_mode {
        return;
    }
    match keychain::get_passphrase(drive_id) {
        // A saved one is never overwritten; one that stopped working was forgotten when it failed.
        Ok(Some(_)) => return,
        Ok(None) => {}
        Err(_) => {
            warn!("keychain read failed; typed passphrase not saved drive_id={drive_id}");
            return;
        }
    }
    if let Some(recovery_id) = &drive.recovery_key_id {
        match restic
            .keys(&mount.join(&drive.repository_path), typed)
            .await
        {
            Ok((current, _)) if current != *recovery_id => {}
            _ => return,
        }
    }
    match keychain::store_passphrase(drive_id, typed) {
        Ok(()) => info!("typed passphrase saved again drive_id={drive_id}"),
        Err(_) => warn!("keychain store failed drive_id={drive_id}"),
    }
}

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
    let passphrase = resolve_passphrase_key(&config, drive_id, passphrase)
        .map_err(|(status, code)| (status, code.to_string()))?;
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

/// Names `key_id` as the drive's recovery key and saves the config with `save`. If that fails,
/// the new key is taken out again: memory keeps naming the earlier one.
fn name_recovery_key(
    config: &mut AgentConfig,
    id: &str,
    key_id: String,
    save: impl FnOnce(&AgentConfig) -> anyhow::Result<()>,
) -> anyhow::Result<()> {
    let Some(d) = config.trusted_drives.get_mut(id) else {
        return Ok(());
    };
    let before = d.recovery_key_id.replace(key_id);
    let saved = save(config);
    if saved.is_err() {
        if let Some(d) = config.trusted_drives.get_mut(id) {
            d.recovery_key_id = before;
        }
    }
    saved
}

/// Makes a recovery passphrase: a second passphrase that opens the backup, checked before it
/// is returned. Replaces the one made earlier on this computer.
pub(crate) async fn recovery_passphrase(
    State(state): State<SharedState>,
    Json(req): Json<RecoveryPassphraseRequest>,
) -> Result<Json<RecoveryPassphraseResponse>, (StatusCode, String)> {
    let typed = req.passphrase.clone();
    let (drive, repo, passphrase, restic, held) =
        take_for_key_change(&state, &req.drive_id, req.passphrase, None).await?;
    let recovery = crate::passphrase::suggest();
    // In its own task, so the backup is let go and the config updated even if the app stops
    // waiting.
    let task_state = state.clone();
    let id = req.drive_id.clone();
    let made = tokio::spawn(async move {
        let made = restic
            .replace_recovery(
                &repo,
                &passphrase,
                &recovery,
                drive.recovery_key_id.as_deref(),
                // Saved before the earlier key goes, so the config always names a key that
                // exists and that the user has seen or is about to see.
                |key_id| async move {
                    let mut guard = task_state.write().await;
                    name_recovery_key(&mut guard.config, &id, key_id, AgentConfig::save)
                },
            )
            .await
            .map(|(_, replaced)| (recovery, replaced));
        held.release().await;
        made
    })
    .await;
    match made {
        Ok(Ok((passphrase, replaced))) => {
            info!("recovery passphrase: made drive_id={}", req.drive_id);
            remember_typed(&state, &req.drive_id, typed).await;
            Ok(Json(RecoveryPassphraseResponse {
                passphrase,
                replaced,
            }))
        }
        Ok(Err(err)) => {
            forget_if_stale(&req.drive_id, typed.is_some(), &err);
            Err(key_restic_err(err))
        }
        Err(_) => Err((
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("something_went_wrong_please_tr"),
        )),
    }
}

/// `restic_err` with the wrong-passphrase answer as a code: the app words it in its own language.
fn key_restic_err(err: anyhow::Error) -> (StatusCode, String) {
    let (status, text) = restic_err(err, &crate::i18n::t("something_went_wrong_please_tr"));
    if status == StatusCode::BAD_REQUEST {
        (status, "wrong_passphrase".to_string())
    } else {
        (status, text)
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
        return Err((StatusCode::BAD_REQUEST, "passphrase_too_short".to_string()));
    }
    // restic reads one line for a new key: a line break would cut the passphrase short.
    if new.contains(['\n', '\r']) {
        return Err((StatusCode::BAD_REQUEST, "invalid_passphrase".to_string()));
    }
    let typed = req.passphrase.is_some();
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
            info!("passphrase changed: drive_id={}", req.drive_id);
            Ok(Json(ChangePassphraseResponse { recovery_kept }))
        }
        Ok(Err(err)) => {
            forget_if_stale(&req.drive_id, typed, &err);
            Err(key_restic_err(err))
        }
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

    #[test]
    fn recovery_key_rolls_back_when_the_config_cannot_be_saved() {
        let mut config = two_backups();
        config.trusted_drives.get_mut("d1").unwrap().recovery_key_id = Some("old".into());
        let key = |c: &crate::config::AgentConfig| c.trusted_drives["d1"].recovery_key_id.clone();
        let failed = name_recovery_key(&mut config, "d1", "new".into(), |_| {
            Err(anyhow::anyhow!("disk full"))
        });
        assert!(failed.is_err());
        assert_eq!(key(&config).as_deref(), Some("old"));
        name_recovery_key(&mut config, "d1", "new".into(), |_| Ok(())).unwrap();
        assert_eq!(key(&config).as_deref(), Some("new"));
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
        assert_eq!(short.1, "passphrase_too_short");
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

    #[test]
    fn a_wrong_passphrase_is_answered_as_a_code_here_and_as_text_elsewhere() {
        let wrong = || anyhow::anyhow!(crate::restic::WRONG_PASSPHRASE);
        assert_eq!(
            key_restic_err(wrong()),
            (StatusCode::BAD_REQUEST, "wrong_passphrase".to_string())
        );
        assert_eq!(
            restic_err(wrong(), "x"),
            (StatusCode::BAD_REQUEST, crate::i18n::t("wrong_passphrase"))
        );
        assert_eq!(
            key_restic_err(anyhow::anyhow!("boom")).0,
            StatusCode::INTERNAL_SERVER_ERROR
        );
    }

    #[test]
    fn only_a_saved_passphrase_that_no_longer_opens_the_backup_is_forgotten() {
        let id = "kc-stale";
        let saved = || keychain::get_passphrase(id).unwrap();
        let wrong = anyhow::anyhow!(crate::restic::WRONG_PASSPHRASE);
        keychain::store_passphrase(id, "old everyday").unwrap();

        // A typed passphrase that is wrong says nothing about the saved one.
        forget_if_stale(id, true, &wrong);
        assert_eq!(saved().as_deref(), Some("old everyday"));

        // The saved one failing for any other reason (unplugged, stopped, drive full): kept.
        for other in [
            crate::restic::BACKUP_CANCELLED,
            crate::restic::DRIVE_FULL,
            crate::restic::DRIVE_READ_ONLY,
            "restic not found in PATH",
        ] {
            forget_if_stale(id, false, &anyhow::anyhow!(other));
            assert_eq!(saved().as_deref(), Some("old everyday"), "{other}");
        }

        // The saved one no longer opens the backup: forgotten, so it is asked for again.
        forget_if_stale(id, false, &wrong);
        assert_eq!(saved(), None);
    }

    #[tokio::test]
    async fn a_typed_passphrase_is_remembered_again_after_a_change_elsewhere() {
        let Some(restic) = Restic::for_test("laptop") else {
            eprintln!("skipping: no restic binary (run scripts/fetch-restic.sh)");
            return;
        };
        let mount = std::env::temp_dir().join(format!("aegis-keys-typed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&mount);
        let id = "kc-typed";
        let mut config = AgentConfig::default();
        let drive: TrustedDrive = serde_json::from_value(serde_json::json!({
            "drive_id": id, "label": id, "repository_path": "repo",
            "repository_id": null, "last_seen_epoch": null
        }))
        .unwrap();
        assert!(drive.options.remember_passphrase);
        config.trusted_drives.insert(id.into(), drive);
        let repo = mount.join("repo");
        restic.init_repo(&repo, "old everyday").await.unwrap();
        keychain::store_passphrase(id, "old everyday").unwrap();

        // Changed on another computer; this computer's plug-in backup then forgets the old
        // one (usb.rs) and waits for it to be typed.
        restic
            .change_passphrase(&repo, "old everyday", "new everyday", None, || Ok(()))
            .await
            .unwrap();
        keychain::delete_passphrase(id).unwrap();

        // Typed, and it opened the backup: saved, so the next plug-in finds it.
        remember_typed_with(&restic, &config, id, &mount, "new everyday").await;
        assert_eq!(
            keychain::get_passphrase(id).unwrap().as_deref(),
            Some("new everyday")
        );
        assert_eq!(
            resolve_passphrase(&config, id, None).unwrap(),
            "new everyday"
        );

        // The recovery passphrase made here is never saved, even when typed.
        let (recovery_id, _) = restic
            .replace_recovery(&repo, "new everyday", "recovery words", None, |_| async {
                Ok(())
            })
            .await
            .unwrap();
        config.trusted_drives.get_mut(id).unwrap().recovery_key_id = Some(recovery_id);
        keychain::delete_passphrase(id).unwrap();
        remember_typed_with(&restic, &config, id, &mount, "recovery words").await;
        assert_eq!(keychain::get_passphrase(id).unwrap(), None);
        remember_typed_with(&restic, &config, id, &mount, "new everyday").await;
        assert_eq!(
            keychain::get_passphrase(id).unwrap().as_deref(),
            Some("new everyday")
        );

        // A different saved one is never overwritten by a typed one.
        keychain::store_passphrase(id, "saved elsewhere").unwrap();
        remember_typed_with(&restic, &config, id, &mount, "new everyday").await;
        assert_eq!(
            keychain::get_passphrase(id).unwrap().as_deref(),
            Some("saved elsewhere")
        );

        // A backup set to ask every time keeps nothing.
        keychain::delete_passphrase(id).unwrap();
        config
            .trusted_drives
            .get_mut(id)
            .unwrap()
            .options
            .remember_passphrase = false;
        remember_typed_with(&restic, &config, id, &mount, "new everyday").await;
        assert_eq!(keychain::get_passphrase(id).unwrap(), None);
        let _ = std::fs::remove_dir_all(&mount);
    }
}

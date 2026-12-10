use crate::logging::Redact;
use crate::restic::{Restic, WRONG_PASSPHRASE};
use crate::state::SharedState;
use anyhow::Context;
use std::path::{Path, PathBuf};
use tracing::{info, warn};

pub async fn quick_verify(restic: &Restic, repo: &Path, passphrase: &str) -> anyhow::Result<()> {
    restic.check_quick(repo, passphrase).await
}

pub async fn deep_verify(restic: &Restic, repo: &Path, passphrase: &str) -> anyhow::Result<()> {
    restic.check_deep(repo, passphrase).await
}

/// "Check this backup thoroughly", asked for once: reads every file of backup `drive_id`, whose
/// entry in `thorough_checks` the caller added. Ok(Some(ok)): the check finished. Ok(None): it
/// stopped (drive unplugged). Nothing is stored either way.
pub async fn thorough(
    state: SharedState,
    drive_id: String,
    mount: PathBuf,
    passphrase: String,
) -> anyhow::Result<Option<bool>> {
    let Some(cancel) = state.read().await.thorough_checks.get(&drive_id).cloned() else {
        return Ok(None);
    };
    let outcome = async {
        // Never next to a backup on the same drive.
        let _turn = crate::backup::drive_turn(&mount).lock_owned().await;
        let config = state.read().await.config.clone();
        let drive = config
            .trusted_drives
            .get(&drive_id)
            .context("unknown backup")?;
        let restic = Restic::resolve(config.restic_path.as_deref()).context("resolve restic")?;
        let repo = mount.join(&drive.repository_path);
        let checked = restic
            .check_deep_cancellable(&repo, &passphrase, cancel.clone())
            .await;
        let unplugged = cancel.is_cancelled() || !repo.join("config").exists();
        anyhow::Ok((checked, unplugged))
    }
    .await;
    {
        let mut guard = state.write().await;
        // Whoever stopped the check (unplug) already removed its mark.
        if !cancel.is_cancelled() {
            guard.thorough_checks.remove(&drive_id);
        }
    }
    let (checked, unplugged) = outcome?;
    if unplugged {
        return Ok(None);
    }
    match checked {
        Ok(()) => {
            info!("thorough check: ok");
            Ok(Some(true))
        }
        Err(err) if err.to_string() == WRONG_PASSPHRASE => Err(err),
        Err(err) => {
            warn!("thorough check failed: {}", Redact::new(err));
            Ok(Some(false))
        }
    }
}

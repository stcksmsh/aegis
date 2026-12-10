//! Aegis backup agent: USB watcher + local HTTP API (127.0.0.1:7878).
//! Runs standalone (`aegis-agent` binary) or embedded in the desktop app.

mod backup;
mod config;
mod devices;
mod drive;
pub mod i18n;
mod ipc;
mod keychain;
mod keys;
mod kit;
mod logging;
mod notifications;
mod passphrase;
mod recovery;
mod report;
mod restic;
mod restore_folder;
mod restore_only;
mod restore_test;
mod retention;
mod sheet;
mod state;
mod usb;
#[cfg(any(not(target_os = "linux"), test))]
mod usb_events;

#[cfg(test)]
mod compat_tests;
mod verify;

pub use crate::ipc::API_ADDR;
pub use crate::logging::{init_logging, log_dir};

use crate::config::AgentConfig;
use crate::logging::Redact;
use crate::restic::Restic;
use crate::state::{AgentRuntimeState, SharedState};
use anyhow::Context;
use std::sync::Arc;
use tokio::sync::RwLock;
use tracing::{error, info, warn};

/// Start IPC server + USB watcher; runs until either task exits.
/// Fails fast if the API port is taken (e.g. agent service already running).
/// `kit_dir`: bundled restic programs copied onto drives as the restore kit, if available.
pub async fn run(kit_dir: Option<std::path::PathBuf>) -> anyhow::Result<()> {
    info!("Aegis agent starting");
    let config = AgentConfig::load().context("load config")?;
    i18n::set_language(config.language.as_deref());
    if Restic::resolve(config.restic_path.as_deref()).is_err() {
        warn!("Restic not available; backups will fail until restic is installed or bundled.");
    }
    let state: SharedState = Arc::new(RwLock::new(AgentRuntimeState::new(config, kit_dir)));
    let listener = tokio::net::TcpListener::bind(API_ADDR)
        .await
        .with_context(|| format!("bind {}", API_ADDR))?;
    // Only the agent owning the port may sweep: another one (the service) may be mid-check.
    restore_test::sweep_leftovers(&std::env::temp_dir());
    let watcher = usb::build_watcher().context("init usb watcher")?;
    let usb_state = state.clone();
    tokio::spawn(async move {
        if let Err(err) = watcher.run(usb_state).await {
            error!("USB watcher failed: {}", Redact::new(err));
        }
    });
    let reminder_state = state.clone();
    tokio::spawn(usb::run_periodic_checks(reminder_state));
    ipc::serve(listener, state).await
}

/// Async command that never opens a console window (GUI app on Windows).
pub(crate) fn command(program: impl AsRef<std::ffi::OsStr>) -> tokio::process::Command {
    #[allow(unused_mut)]
    let mut cmd = tokio::process::Command::new(program);
    #[cfg(windows)]
    cmd.creation_flags(CREATE_NO_WINDOW);
    cmd
}

#[cfg(windows)]
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

/// Blocking variant of [`command`].
pub(crate) fn std_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    #[allow(unused_mut)]
    let mut cmd = std::process::Command::new(program);
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut cmd, CREATE_NO_WINDOW);
    cmd
}

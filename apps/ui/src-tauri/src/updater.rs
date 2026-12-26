//! Automatic updates (Tauri updater, signed). Policy (COMPATIBILITY.md, "Versions"):
//! - fixes for this version (same major.minor, `track-X.Y`) install automatically;
//! - newer minors (`track-X`) install automatically only if flagged `"security": true`,
//!   otherwise the user is told and installs with one click;
//! - a new major never installs by itself;
//! - pre-releases (`track-beta`) only with beta updates on; then they install automatically
//!   within the same major;
//! - nothing installs while a backup, restore or drive setup runs (agent "hold").
//!
//! The policy comes from the agent config (`update_policy`: security | all | off, and
//! `beta_updates`).

use semver::Version;
use std::sync::Mutex;
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_updater::{Update, UpdaterExt};

const RELEASES: &str = "https://github.com/stcksmsh/aegis/releases/download";
const AGENT: &str = "http://127.0.0.1:7878/v1";
const FIRST_CHECK: Duration = Duration::from_secs(120);
const CHECK_EVERY: Duration = Duration::from_secs(6 * 3600);
const BUSY_RETRY: Duration = Duration::from_secs(600);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Policy {
    Security,
    All,
    Off,
}

#[derive(Debug, PartialEq, Eq)]
pub enum Action {
    Install,
    Notify,
    Ignore,
}

/// What to do with `candidate` while running `current`.
pub fn decide(
    current: &Version,
    candidate: &Version,
    security: bool,
    policy: Policy,
    beta: bool,
) -> Action {
    if policy == Policy::Off || candidate <= current {
        return Action::Ignore;
    }
    let prerelease = !candidate.pre.is_empty();
    if prerelease && !beta {
        return Action::Ignore;
    }
    if candidate.major != current.major {
        return Action::Notify;
    }
    if prerelease {
        return Action::Install;
    }
    let same_minor = candidate.minor == current.minor;
    match policy {
        Policy::All => Action::Install,
        Policy::Security if same_minor || security => Action::Install,
        _ => Action::Notify,
    }
}

/// A version found in a feed.
struct Offer<T> {
    version: Version,
    security: bool,
    update: T,
}

/// The offer to act on, given the result of checking each feed; failed checks don't count.
/// The newest version that installs by itself wins. Only when there is none is the user told
/// about the newest other one: otherwise a new minor would hide the fixes for this version.
fn choose<T>(
    current: &Version,
    checks: Vec<anyhow::Result<Option<Offer<T>>>>,
    policy: Policy,
    beta: bool,
) -> Option<(Action, Offer<T>)> {
    checks
        .into_iter()
        .filter_map(|check| check.ok().flatten())
        .map(|o| {
            let action = decide(current, &o.version, o.security, policy, beta);
            (action, o)
        })
        .filter(|(action, _)| *action != Action::Ignore)
        .max_by(|(a, x), (b, y)| {
            (*a == Action::Install, &x.version).cmp(&(*b == Action::Install, &y.version))
        })
}

/// Update feeds to check, most specific first.
pub fn endpoints(current: &Version, policy: Policy, beta: bool) -> Vec<String> {
    let feed = |track: String| format!("{RELEASES}/{track}/latest.json");
    let mut feeds = match policy {
        Policy::Off => return vec![],
        Policy::All => vec![feed(format!("track-{}", current.major))],
        Policy::Security => vec![
            feed(format!("track-{}.{}", current.major, current.minor)),
            feed(format!("track-{}", current.major)),
        ],
    };
    if beta {
        feeds.push(feed("track-beta".into()));
    }
    feeds
}

/// An update the user was told about, installed when they click.
#[derive(Default)]
pub struct Pending(Mutex<Option<Update>>);

pub fn spawn(app: AppHandle) {
    app.manage(Pending::default());
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(FIRST_CHECK).await;
        loop {
            if let Err(err) = check_once(&app).await {
                tracing::warn!("update check failed: {err:#}");
            }
            tokio::time::sleep(CHECK_EVERY).await;
        }
    });
}

fn configured(app: &AppHandle) -> bool {
    app.config()
        .plugins
        .0
        .get("updater")
        .and_then(|u| u.get("pubkey"))
        .and_then(|k| k.as_str())
        .is_some_and(|k| !k.trim().is_empty())
}

/// The agent's `update_policy` and `beta_updates`.
async fn settings() -> (Policy, bool) {
    let status: Option<serde_json::Value> = async {
        reqwest::get(format!("{AGENT}/status"))
            .await
            .ok()?
            .json()
            .await
            .ok()
    }
    .await;
    let status = status.unwrap_or_default();
    let policy = match status["config"]["update_policy"].as_str() {
        Some("all") => Policy::All,
        Some("off") => Policy::Off,
        _ => Policy::Security,
    };
    let beta = status["config"]["beta_updates"].as_bool().unwrap_or(false);
    (policy, beta)
}

async fn check_feed(app: &AppHandle, url: &str) -> anyhow::Result<Option<Offer<Update>>> {
    let updater = app
        .updater_builder()
        .endpoints(vec![url.parse()?])?
        .build()?;
    let Some(update) = updater.check().await? else {
        return Ok(None);
    };
    Ok(Some(Offer {
        version: Version::parse(&update.version)?,
        security: update.raw_json["security"].as_bool().unwrap_or(false),
        update,
    }))
}

async fn check_once(app: &AppHandle) -> anyhow::Result<()> {
    if !configured(app) {
        tracing::debug!("updater: no signing key configured; skipping");
        return Ok(());
    }
    let (policy, beta) = settings().await;
    let current = app.package_info().version.clone();
    let mut checks = Vec::new();
    for url in endpoints(&current, policy, beta) {
        let check = check_feed(app, &url).await;
        if let Err(err) = &check {
            tracing::warn!("updater: checking {url} failed: {err:#}");
        }
        checks.push(check);
    }
    match choose(&current, checks, policy, beta) {
        Some((Action::Install, offer)) => {
            tracing::info!("updater: installing {} automatically", offer.version);
            install_when_idle(app, offer.update).await?;
        }
        Some((Action::Notify, offer)) => {
            tracing::info!("updater: {} available; asking the user", offer.version);
            let _ = app.emit("update-available", offer.version.to_string());
            *app.state::<Pending>().0.lock().unwrap() = Some(offer.update);
        }
        _ => {}
    }
    Ok(())
}

/// Ask the agent to hold new work; fails while something runs.
async fn hold(on: bool) -> anyhow::Result<bool> {
    let res = reqwest::Client::new()
        .post(format!("{AGENT}/maintenance"))
        .json(&serde_json::json!({ "hold": on }))
        .send()
        .await?;
    Ok(res.status().is_success())
}

async fn install_when_idle(app: &AppHandle, update: Update) -> anyhow::Result<()> {
    while !hold(true).await? {
        tracing::info!("updater: backup or restore running; retrying later");
        tokio::time::sleep(BUSY_RETRY).await;
    }
    install(app, &update).await
}

/// Agent hold must already be taken. Restarts the app on success.
async fn install(app: &AppHandle, update: &Update) -> anyhow::Result<()> {
    match update.download_and_install(|_, _| {}, || {}).await {
        Ok(()) => {
            tracing::info!("updater: installed {}; restarting", update.version);
            app.restart();
        }
        Err(err) => {
            let _ = hold(false).await;
            Err(err.into())
        }
    }
}

/// "Install now" from the update banner (explicit consent; also for a new major).
#[tauri::command]
pub async fn install_update(app: AppHandle) -> Result<(), String> {
    let pending = app.state::<Pending>().0.lock().unwrap().take();
    let Some(update) = pending else {
        return Err("No update is waiting.".into());
    };
    const FAILED: &str = "The update couldn't be installed. Aegis will try again later.";
    let keep = |update| *app.state::<Pending>().0.lock().unwrap() = Some(update);
    match hold(true).await {
        Ok(true) => {}
        Ok(false) => {
            keep(update);
            return Err("A backup or restore is running. Try again when it's done.".into());
        }
        Err(e) => {
            tracing::error!("updater: hold failed: {e}");
            keep(update);
            return Err(FAILED.into());
        }
    }
    if let Err(e) = install(&app, &update).await {
        tracing::error!("updater: install failed: {e}");
        // Keep it, so "Install and restart" can be tried again.
        keep(update);
        return Err(FAILED.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(s: &str) -> Version {
        Version::parse(s).unwrap()
    }

    #[test]
    fn security_policy() {
        let p = Policy::Security;
        let cur = v("1.0.2");
        assert_eq!(
            decide(&cur, &v("1.0.3"), false, p, false),
            Action::Install,
            "patch"
        );
        assert_eq!(
            decide(&cur, &v("1.1.0"), false, p, false),
            Action::Notify,
            "minor"
        );
        assert_eq!(
            decide(&cur, &v("1.1.0"), true, p, false),
            Action::Install,
            "security minor"
        );
        assert_eq!(
            decide(&cur, &v("2.0.0"), true, p, false),
            Action::Notify,
            "major never auto"
        );
        assert_eq!(
            decide(&cur, &v("1.0.2"), true, p, false),
            Action::Ignore,
            "same"
        );
        assert_eq!(
            decide(&cur, &v("1.0.1"), true, p, false),
            Action::Ignore,
            "older"
        );
    }

    #[test]
    fn all_and_off_policies() {
        let cur = v("1.0.0");
        assert_eq!(
            decide(&cur, &v("1.4.0"), false, Policy::All, false),
            Action::Install
        );
        assert_eq!(
            decide(&cur, &v("2.0.0"), false, Policy::All, false),
            Action::Notify
        );
        assert_eq!(
            decide(&cur, &v("1.0.1"), true, Policy::Off, false),
            Action::Ignore
        );
        assert!(endpoints(&cur, Policy::Off, false).is_empty());
    }

    #[test]
    fn prereleases() {
        let cur = v("1.0.0");
        let beta = v("1.1.0-beta.1");
        for policy in [Policy::Security, Policy::All] {
            assert_eq!(decide(&cur, &beta, true, policy, false), Action::Ignore);
            assert_eq!(decide(&cur, &beta, false, policy, true), Action::Install);
            assert_eq!(
                decide(&cur, &v("2.0.0-beta.1"), true, policy, true),
                Action::Notify,
                "newer major"
            );
        }
        assert_eq!(
            decide(&cur, &beta, true, Policy::Off, true),
            Action::Ignore,
            "updates off wins"
        );
        // Final versions follow the policy whether or not betas are on.
        assert_eq!(
            decide(&cur, &v("1.1.0"), false, Policy::Security, true),
            Action::Notify
        );
    }

    #[test]
    fn turned_off_while_on_a_beta() {
        let cur = v("1.1.0-beta.5");
        let p = Policy::Security;
        assert_eq!(
            decide(&cur, &v("1.1.0-rc.1"), false, p, false),
            Action::Ignore
        );
        assert_eq!(
            decide(&cur, &v("1.0.9"), false, p, false),
            Action::Ignore,
            "no downgrade"
        );
        assert_eq!(
            decide(&cur, &v("1.1.0"), false, p, false),
            Action::Install,
            "final"
        );
    }

    fn offer(version: &str) -> anyhow::Result<Option<Offer<()>>> {
        Ok(Some(Offer {
            version: v(version),
            security: false,
            update: (),
        }))
    }

    fn chosen(
        current: &str,
        checks: Vec<anyhow::Result<Option<Offer<()>>>>,
        beta: bool,
    ) -> Option<(Action, String)> {
        choose(&v(current), checks, Policy::Security, beta)
            .map(|(action, o)| (action, o.version.to_string()))
    }

    #[test]
    fn newest_offer_wins_and_a_failed_feed_is_skipped() {
        let missing = || Err(anyhow::anyhow!("404"));
        let install = |version: &str| Some((Action::Install, version.to_string()));
        let cur = "1.1.0-beta.4";
        let order = ["1.1.0-beta.5", "1.1.0-rc.1", "1.1.0"];
        for pair in order.windows(2) {
            let (older, newer) = (pair[0], pair[1]);
            for (a, b) in [(older, newer), (newer, older)] {
                let checks = vec![missing(), offer(a), offer(b)];
                assert_eq!(chosen(cur, checks, true), install(newer));
            }
        }
        // A newer one that is ignored doesn't hide one that isn't.
        let checks = vec![missing(), offer("1.1.0"), offer("1.1.1-beta.1")];
        assert_eq!(chosen(cur, checks, false), install("1.1.0"));
        assert_eq!(chosen(cur, vec![missing(), Ok(None)], true), None);
    }

    #[test]
    fn a_version_only_offered_does_not_hold_back_a_fix() {
        let checks = vec![offer("1.0.3"), offer("1.1.0"), offer("2.0.0-beta.1")];
        assert_eq!(
            chosen("1.0.2", checks, true),
            Some((Action::Install, "1.0.3".into()))
        );
        let checks = vec![Ok(None), offer("1.1.0"), offer("2.0.0-beta.1")];
        assert_eq!(
            chosen("1.0.2", checks, true),
            Some((Action::Notify, "2.0.0-beta.1".into()))
        );
    }

    #[test]
    fn updater_config_parses() {
        // A bad plugin config stops the app from starting; check it like the plugin does.
        let conf: serde_json::Value =
            serde_json::from_str(include_str!("../tauri.conf.json")).unwrap();
        let cfg: tauri_plugin_updater::Config =
            serde_json::from_value(conf["plugins"]["updater"].clone()).unwrap();
        assert!(cfg.require_signed_version);
    }

    #[test]
    fn feeds_most_specific_first() {
        assert_eq!(
            endpoints(&v("1.0.3"), Policy::Security, false),
            vec![
                format!("{RELEASES}/track-1.0/latest.json"),
                format!("{RELEASES}/track-1/latest.json"),
            ]
        );
        assert_eq!(
            endpoints(&v("1.2.0"), Policy::All, false),
            vec![format!("{RELEASES}/track-1/latest.json")]
        );
        assert_eq!(
            endpoints(&v("1.1.0"), Policy::Security, true),
            vec![
                format!("{RELEASES}/track-1.1/latest.json"),
                format!("{RELEASES}/track-1/latest.json"),
                format!("{RELEASES}/track-beta/latest.json"),
            ]
        );
        assert_eq!(
            endpoints(&v("1.1.0"), Policy::All, true),
            vec![
                format!("{RELEASES}/track-1/latest.json"),
                format!("{RELEASES}/track-beta/latest.json"),
            ]
        );
        assert!(endpoints(&v("1.1.0"), Policy::Off, true).is_empty());
    }
}

use crate::retention::RetentionPolicy;
use crate::state::RunResult;
use anyhow::Context;
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

/// Max length for in-app drive/source labels (stored on drive and in config). Prevents abuse from untrusted marker files.
pub const LABEL_MAX_LEN: usize = 512;

/// Sanitize a label from user input or from disk (untrusted): trim, remove control chars, limit length. Returns None if empty after sanitize.
pub fn sanitize_label(s: &str) -> Option<String> {
    let t = s.trim();
    let out: String = t
        .chars()
        .filter(|c| !c.is_control())
        .take(LABEL_MAX_LEN)
        .collect();
    let out = out.trim();
    if out.is_empty() {
        None
    } else {
        Some(out.to_string())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BackupSource {
    pub label: String,
    /// Absolute or user-relative path. Never display this in logs/UI.
    pub path: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrustedDrive {
    pub drive_id: String,
    pub label: Option<String>,
    /// Repository path relative to the mount root.
    pub repository_path: String,
    pub repository_id: Option<String>,
    pub last_seen_epoch: Option<u64>,
    /// When a backup to this drive last completed successfully.
    #[serde(default)]
    pub last_backup_epoch: Option<u64>,
    /// Snapshot ID of the last backup made on this computer. None means none was made here yet
    /// (a backup continued from the drive has a `last_backup_epoch` but no ID), which is what
    /// starts the first-backup restore check.
    #[serde(default)]
    pub last_backup_snapshot_id: Option<String>,
    /// If set, backup only these sources to this drive; otherwise use global backup_sources.
    #[serde(default)]
    pub backup_sources: Option<Vec<BackupSource>>,
    /// Files per folder (keyed by source path) at the last backup, to notice folders that shrank.
    #[serde(default)]
    pub file_counts: HashMap<String, u64>,
    /// Outcome of the last check that files come back from this backup (restore_test.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub restore_test: Option<RestoreTest>,
    /// What and how this backup saves (config v2; v1 had one set for the whole computer).
    #[serde(default)]
    pub options: BackupOptions,
    /// Key of the recovery passphrase made on this computer (1.1), replaced by the next one.
    /// A recovery passphrase made on another computer has a key unknown here.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub recovery_key_id: Option<String>,
    /// Fields written by a newer Aegis; kept as-is on save.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

/// Options each backup has for itself.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct BackupOptions {
    pub include_patterns: Vec<String>,
    pub exclude_patterns: Vec<String>,
    pub retention: RetentionPolicy,
    pub quick_verify: bool,
    pub deep_verify: bool,
    /// Before a backup, delete the oldest backups while the drive has under 10% free.
    pub delete_oldest_when_full: bool,
    pub auto_backup_on_insert: bool,
    pub remember_passphrase: bool,
    /// Remind to back up when this backup hasn't run in this many days. 0 = off.
    pub reminder_days: u32,
    /// While the drive stays plugged in, back up again after this many hours. 0 = off.
    pub backup_interval_hours: u32,
    /// Set by a backup that saw many files change or disappear: no old version is deleted
    /// (cleanup, making room) until the user confirms on the card. Not a choice the user edits;
    /// skipped when false, so the frozen top-level copy never carries it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub cleanup_hold: bool,
    /// Files in the last finished backup, to notice the next mass change. None before 1.1.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_file_count: Option<u64>,
}

impl Default for BackupOptions {
    fn default() -> Self {
        Self {
            include_patterns: Vec::new(),
            exclude_patterns: vec![
                "node_modules".to_string(),
                ".cache".to_string(),
                "*.tmp".to_string(),
                "Thumbs.db".to_string(),
                ".DS_Store".to_string(),
                "$RECYCLE.BIN".to_string(),
                ".Trash*".to_string(),
                "~$*".to_string(),
            ],
            retention: RetentionPolicy::default(),
            quick_verify: true,
            deep_verify: false,
            delete_oldest_when_full: true,
            auto_backup_on_insert: true,
            remember_passphrase: true,
            reminder_days: 7,
            backup_interval_hours: 0,
            cleanup_hold: false,
            last_file_count: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestoreTest {
    /// When the check finished (epoch seconds).
    pub epoch: u64,
    /// True if every file compared came back exactly as it is on this computer.
    pub ok: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AgentConfig {
    /// Config schema version; see COMPATIBILITY.md. Missing = 1.
    #[serde(default = "config_version_one")]
    pub config_version: u32,
    pub trusted_drives: HashMap<String, TrustedDrive>,
    pub backup_sources: Vec<BackupSource>,
    pub paranoid_mode: bool,
    /// Optional override for the restic binary path.
    pub restic_path: Option<String>,
    /// Which app updates install by themselves (Settings > Updates).
    #[serde(default)]
    pub update_policy: UpdatePolicy,
    /// Also get beta versions. None = never chosen (see `settle_beta_updates`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub beta_updates: Option<bool>,
    /// Language picked in Settings ("en", "sr", "sv", ...); None or not offered = the computer's
    /// language.
    #[serde(default)]
    pub language: Option<String>,
    /// Backups from another computer opened here only to get files back (key = instance id).
    /// Kept apart from `trusted_drives` so nothing that backs up, reminds or lists backups
    /// ever sees them; only restore looks them up (`restorable`). Never saved: forgotten when the
    /// drive is unplugged or the app restarts.
    #[serde(skip)]
    pub restore_drives: HashMap<String, TrustedDrive>,
    /// Each backup's last finished run (key = drive_id), so a problem stays on its card after a
    /// restart. A run this version can't read is dropped.
    #[serde(
        default,
        skip_serializing_if = "HashMap::is_empty",
        deserialize_with = "readable_runs"
    )]
    pub last_runs: HashMap<String, RunResult>,
    /// v1's computer-wide options, still written at the top level so an older 1.x can start
    /// after a downgrade (COMPATIBILITY.md). Write-only: set from the v1 values by the migration
    /// (defaults in a fresh config) and never read or changed afterwards; each backup's
    /// `options` is what counts.
    #[serde(flatten)]
    frozen_v1_options: BackupOptions,
    /// Fields written by a newer Aegis; kept as-is on save.
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum UpdatePolicy {
    /// Fixes for this version, plus newer versions flagged as security updates.
    #[default]
    Security,
    /// Every update within the same major version.
    All,
    /// Never install automatically.
    Off,
}

/// Newest config schema this build writes.
pub const CONFIG_VERSION: u32 = 2;

fn config_version_one() -> u32 {
    1
}

fn readable_runs<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> Result<HashMap<String, RunResult>, D::Error> {
    let all = Map::<String, Value>::deserialize(d)?;
    Ok(all
        .into_iter()
        .filter_map(|(id, run)| Some((id, serde_json::from_value(run).ok()?)))
        .collect())
}

impl Default for AgentConfig {
    fn default() -> Self {
        Self {
            config_version: CONFIG_VERSION,
            trusted_drives: HashMap::new(),
            backup_sources: vec![
                BackupSource {
                    label: "Documents".to_string(),
                    path: "~/Documents".to_string(),
                },
                BackupSource {
                    label: "Pictures".to_string(),
                    path: "~/Pictures".to_string(),
                },
                BackupSource {
                    label: "Desktop".to_string(),
                    path: "~/Desktop".to_string(),
                },
            ],
            paranoid_mode: false,
            restic_path: None,
            update_policy: UpdatePolicy::Security,
            beta_updates: None,
            language: None,
            restore_drives: HashMap::new(),
            last_runs: HashMap::new(),
            frozen_v1_options: BackupOptions::default(),
            extra: Map::new(),
        }
    }
}

impl AgentConfig {
    pub fn load() -> anyhow::Result<Self> {
        Self::load_from(&Self::config_path()?, env!("CARGO_PKG_VERSION"))
    }

    /// `version`: the running Aegis version.
    fn load_from(path: &Path, version: &str) -> anyhow::Result<Self> {
        if !path.exists() {
            let mut config = Self::default();
            config.settle_beta_updates(version);
            config.save_to(path)?;
            return Ok(config);
        }
        let content = fs::read_to_string(path).context("read config")?;
        let mut config: AgentConfig = serde_json::from_str(&content).context("parse config")?;
        config.migrate();
        for drive in config.trusted_drives.values_mut() {
            if let Some(l) = &drive.label {
                drive.label = sanitize_label(l);
            }
            if let Some(ref mut sources) = drive.backup_sources {
                for src in sources.iter_mut() {
                    src.label = sanitize_label(&src.label).unwrap_or_else(|| "Source".to_string());
                }
            }
        }
        for src in &mut config.backup_sources {
            src.label = sanitize_label(&src.label).unwrap_or_else(|| "Source".to_string());
        }
        config.enforce_security_invariants();
        if config.settle_beta_updates(version) {
            // Not worth refusing to start: the next save writes it too.
            if let Err(err) = config.save_to(path) {
                tracing::warn!("couldn't save the beta updates choice: {err:#}");
            }
        }
        Ok(config)
    }

    /// Whoever runs a pre-release without having chosen gets beta updates on, so they stay a
    /// tester after the final version arrives. True if that changed the config.
    fn settle_beta_updates(&mut self, version: &str) -> bool {
        // Build metadata (after "+") may contain a hyphen too.
        let prerelease = version.split('+').next().is_some_and(|v| v.contains('-'));
        let settle = prerelease && self.beta_updates.is_none();
        if settle {
            self.beta_updates = Some(true);
        }
        settle
    }

    pub fn save(&self) -> anyhow::Result<()> {
        self.save_to(&Self::config_path()?)
    }

    fn save_to(&self, path: &Path) -> anyhow::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).context("create config dir")?;
        }
        let content = serde_json::to_string_pretty(self).context("serialize config")?;
        fs::write(path, content).context("write config")?;
        Ok(())
    }

    pub fn config_path() -> anyhow::Result<PathBuf> {
        // E2E tests simulate two computers on one machine; Windows ignores APPDATA for this.
        if let Some(dir) = std::env::var_os("AEGIS_CONFIG_DIR") {
            return Ok(PathBuf::from(dir).join("config.json"));
        }
        // Unit tests never read or write the real config of whoever runs them.
        #[cfg(test)]
        return Ok(std::env::temp_dir()
            .join(format!("aegis-test-{}", std::process::id()))
            .join("config.json"));
        #[cfg(not(test))]
        {
            let proj = ProjectDirs::from("com", "aegis", "Aegis").context("resolve config dir")?;
            Ok(proj.config_dir().join("config.json"))
        }
    }

    /// Keeps `run` as its backup's last result. False when no backup set up here made it.
    pub fn update_last_run(&mut self, run: &RunResult) -> bool {
        let known = &self.trusted_drives;
        self.last_runs.retain(|id, _| known.contains_key(id));
        match run.drive_id.as_ref() {
            Some(id) if known.contains_key(id) => {
                self.last_runs.insert(id.clone(), run.clone());
                true
            }
            _ => false,
        }
    }

    pub fn update_last_seen(&mut self, drive_id: &str) {
        if let Some(drive) = self.trusted_drives.get_mut(drive_id) {
            drive.last_seen_epoch = Some(now_epoch());
        }
    }

    /// Record that a backup to this drive completed (for per-drive "last backup" in UI).
    pub fn update_last_backup(&mut self, drive_id: &str, epoch: u64, snapshot_id: Option<String>) {
        if let Some(drive) = self.trusted_drives.get_mut(drive_id) {
            drive.last_backup_epoch = Some(epoch);
            // A run that made no backup doesn't make the next one count as the first.
            drive.last_backup_snapshot_id = snapshot_id.or(drive.last_backup_snapshot_id.take());
        }
    }

    /// v1 -> v2: every backup gets its own copy of the computer-wide options, so nothing
    /// changes for it. The top-level copy stays frozen for older versions.
    fn migrate(&mut self) {
        if self.config_version < 2 {
            for drive in self.trusted_drives.values_mut() {
                drive.options = self.frozen_v1_options.clone();
            }
            self.config_version = CONFIG_VERSION;
        }
    }

    pub fn enforce_security_invariants(&mut self) {
        if self.paranoid_mode {
            for drive in self.trusted_drives.values_mut() {
                drive.options.remember_passphrase = false;
            }
        }
    }

    pub fn is_first_run(&self) -> bool {
        self.trusted_drives.is_empty()
    }

    /// A backup restore may read: one this computer backs up to, or one opened to get files back.
    pub fn restorable(&self, drive_id: &str) -> Option<&TrustedDrive> {
        self.trusted_drives
            .get(drive_id)
            .or_else(|| self.restore_drives.get(drive_id))
    }

    pub fn repository_path_for(&self, drive_id: &str, mount_root: &Path) -> Option<PathBuf> {
        let drive = self.trusted_drives.get(drive_id)?;
        Some(mount_root.join(&drive.repository_path))
    }

    /// Sources to back up for this drive: drive-specific if set, else global.
    pub fn backup_sources_for_drive(&self, drive_id: &str) -> Vec<BackupSource> {
        self.trusted_drives
            .get(drive_id)
            .and_then(|d| d.backup_sources.clone())
            .unwrap_or_else(|| self.backup_sources.clone())
    }

    /// True if another trusted drive already has this label (case-insensitive).
    pub fn label_exists(&self, label: &str, exclude_drive_id: Option<&str>) -> bool {
        let label_lower = label.trim().to_lowercase();
        if label_lower.is_empty() {
            return false;
        }
        for (id, drive) in &self.trusted_drives {
            if exclude_drive_id.map(|e| e == id.as_str()).unwrap_or(false) {
                continue;
            }
            if let Some(ref l) = drive.label {
                if l.trim().to_lowercase() == label_lower {
                    return true;
                }
            }
        }
        false
    }
}

fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn sanitize_label_empty_and_whitespace() {
        assert_eq!(sanitize_label(""), None);
        assert_eq!(sanitize_label("   "), None);
        assert_eq!(sanitize_label("\t\n"), None);
    }

    #[test]
    fn sanitize_label_trim() {
        assert_eq!(sanitize_label("  my drive  "), Some("my drive".to_string()));
    }

    #[test]
    fn sanitize_label_strips_control_chars() {
        assert_eq!(sanitize_label("a\u{00}b\u{1f}c"), Some("abc".to_string()));
        assert_eq!(sanitize_label("ok\u{0c}"), Some("ok".to_string()));
    }

    #[test]
    fn sanitize_label_caps_length() {
        let long = "a".repeat(LABEL_MAX_LEN + 100);
        let out = sanitize_label(&long).unwrap();
        assert_eq!(out.len(), LABEL_MAX_LEN);
        assert!(out.chars().all(|c| c == 'a'));
    }

    #[test]
    fn sanitize_label_unicode_ok() {
        assert_eq!(sanitize_label("ドライブ"), Some("ドライブ".to_string()));
    }

    #[test]
    fn unknown_fields_survive_round_trip() {
        let mut v = serde_json::to_value(AgentConfig::default()).unwrap();
        v["future_setting"] = Value::from("x");
        v["trusted_drives"]["d1"] = serde_json::json!({
            "drive_id": "d1", "label": null, "repository_path": ".aegis/repo",
            "repository_id": null, "last_seen_epoch": null, "future_drive_field": 7
        });
        let cfg: AgentConfig = serde_json::from_value(v).unwrap();
        let out = serde_json::to_value(&cfg).unwrap();
        assert_eq!(out["future_setting"], "x");
        assert_eq!(out["trusted_drives"]["d1"]["future_drive_field"], 7);
        assert_eq!(out["config_version"], CONFIG_VERSION);
    }

    #[test]
    fn last_runs_kept_per_backup_and_unreadable_ones_dropped() {
        let mut v = serde_json::to_value(AgentConfig::default()).unwrap();
        assert!(v.get("last_runs").is_none(), "not written while empty");
        let run = |id: &str, status: &str| {
            serde_json::json!({
                "drive_id": id, "status": status, "phase": "Completed", "started_epoch": 1,
                "finished_epoch": 2, "message": "", "interrupted": false, "snapshot_id": null,
                "repository_id": null, "data_added": null, "files_processed": null,
                "code": "drive_full"
            })
        };
        v["last_runs"] =
            serde_json::json!({ "a": run("a", "Failed"), "b": run("b", "NotAStatus") });
        let mut cfg: AgentConfig = serde_json::from_value(v).unwrap();
        assert_eq!(cfg.last_runs.len(), 1, "b's run can't be read and goes");
        assert_eq!(cfg.last_runs["a"].code.as_deref(), Some("drive_full"));

        // A run of a backup set up here is kept; one of a forgotten backup goes.
        let mut fine: RunResult = serde_json::from_value(run("c", "Success")).unwrap();
        fine.code = None;
        cfg.trusted_drives.insert(
            "c".into(),
            serde_json::from_value(serde_json::json!({
                "drive_id": "c", "label": null, "repository_path": ".aegis/repo",
                "repository_id": null, "last_seen_epoch": null
            }))
            .unwrap(),
        );
        assert!(cfg.update_last_run(&fine));
        assert_eq!(cfg.last_runs.keys().collect::<Vec<_>>(), ["c"]);
        fine.drive_id = Some("never-set-up".into());
        assert!(
            !cfg.update_last_run(&fine),
            "nothing to keep, nothing to save"
        );
        assert_eq!(cfg.last_runs.keys().collect::<Vec<_>>(), ["c"]);
    }

    #[test]
    fn unknown_fields_of_a_saved_run_survive_rewrite() {
        let drive = |id: &str| {
            serde_json::json!({
                "drive_id": id, "label": null, "repository_path": ".aegis/repo",
                "repository_id": null, "last_seen_epoch": null
            })
        };
        let run = |id: &str| {
            serde_json::json!({
                "drive_id": id, "status": "Success", "phase": "Completed", "started_epoch": 1,
                "finished_epoch": 2, "message": "", "interrupted": false, "snapshot_id": null,
                "repository_id": null, "data_added": null, "files_processed": null
            })
        };
        let mut v = serde_json::to_value(AgentConfig::default()).unwrap();
        v["trusted_drives"] = serde_json::json!({ "a": drive("a"), "b": drive("b") });
        v["last_runs"] = serde_json::json!({ "a": run("a") });
        v["last_runs"]["a"]["future_field"] = Value::from(5);
        let rewrite = |cfg: &AgentConfig| -> AgentConfig {
            serde_json::from_str(&serde_json::to_string_pretty(cfg).unwrap()).unwrap()
        };

        // Read and written back unchanged.
        let mut cfg = rewrite(&serde_json::from_value(v).unwrap());
        assert_eq!(
            serde_json::to_value(&cfg).unwrap()["last_runs"]["a"]["future_field"],
            5
        );

        // Another backup's run is saved next to it.
        let mut b: RunResult = serde_json::from_value(run("b")).unwrap();
        assert!(cfg.update_last_run(&b));
        let mut cfg = rewrite(&cfg);
        let out = serde_json::to_value(&cfg).unwrap();
        assert_eq!(out["last_runs"]["a"]["future_field"], 5);
        assert!(out["last_runs"]["b"].get("future_field").is_none());

        // A new run of the same backup replaces the old one, unknown fields and all.
        b.drive_id = Some("a".into());
        assert!(cfg.update_last_run(&b));
        let out = serde_json::to_value(rewrite(&cfg)).unwrap();
        assert!(out["last_runs"]["a"].get("future_field").is_none());
    }

    #[test]
    fn tests_never_use_the_real_config() {
        if std::env::var_os("AEGIS_CONFIG_DIR").is_some() {
            return;
        }
        let path = AgentConfig::config_path().unwrap();
        let real = ProjectDirs::from("com", "aegis", "Aegis").unwrap();
        assert!(!path.starts_with(real.config_dir()), "{}", path.display());
        assert!(path.starts_with(std::env::temp_dir()));
    }

    #[test]
    fn beta_updates_settle_on_a_prerelease_only_when_never_chosen() {
        let dir = std::env::temp_dir().join(format!("aegis-beta-{}", std::process::id()));
        let path = dir.join("config.json");
        let _ = fs::remove_dir_all(&dir);
        let load = |version: &str| AgentConfig::load_from(&path, version).unwrap();
        let saved = || -> Value {
            serde_json::from_str::<Value>(&fs::read_to_string(&path).unwrap()).unwrap()
                ["beta_updates"]
                .clone()
        };

        // Final version, new and existing config: stays not chosen.
        for version in ["1.1.0", "1.1.0+build-7"] {
            assert_eq!(load(version).beta_updates, None);
            assert_eq!(saved(), Value::Null);
        }
        // Existing config on a pre-release: on, saved, and still on after the final version.
        assert_eq!(load("1.1.0-beta.4").beta_updates, Some(true));
        assert_eq!(saved(), true);
        assert_eq!(load("1.1.0").beta_updates, Some(true));

        // A saved off stays off.
        let mut config = load("1.1.0-beta.4");
        config.beta_updates = Some(false);
        config.save_to(&path).unwrap();
        assert_eq!(load("1.1.0-rc.1").beta_updates, Some(false));
        assert_eq!(saved(), false);

        // First start ever, on a pre-release.
        fs::remove_file(&path).unwrap();
        assert_eq!(load("1.1.0-beta.4").beta_updates, Some(true));
        assert_eq!(saved(), true);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn old_config_without_version_loads_as_v1() {
        let mut v = serde_json::to_value(AgentConfig::default()).unwrap();
        v.as_object_mut().unwrap().remove("config_version");
        let cfg: AgentConfig = serde_json::from_value(v).unwrap();
        assert_eq!(cfg.config_version, 1);
    }

    /// A 1.0/1.1 config: options for the whole computer, none per backup.
    fn v1_config() -> Value {
        let drive = |id: &str| {
            serde_json::json!({
                "drive_id": id, "label": id, "repository_path": ".aegis/repo",
                "repository_id": null, "last_seen_epoch": null
            })
        };
        serde_json::json!({
            "config_version": 1,
            "trusted_drives": {"d1": drive("d1"), "d2": drive("d2")},
            "backup_sources": [],
            "include_patterns": ["*.doc"],
            "exclude_patterns": ["*.iso"],
            "retention": {"enabled": true, "keep_last": 1, "keep_daily": 0, "keep_weekly": 0,
                          "keep_monthly": 0, "keep_yearly": 0, "min_snapshots": 1},
            "quick_verify": false,
            "deep_verify": true,
            "delete_oldest_when_full": false,
            "auto_backup_on_insert": false,
            "remember_passphrase": false,
            "paranoid_mode": false,
            "restic_path": null,
            "reminder_days": 3,
            "backup_interval_hours": 4
        })
    }

    fn load_value(v: Value) -> AgentConfig {
        let mut cfg: AgentConfig = serde_json::from_value(v).unwrap();
        cfg.migrate();
        cfg
    }

    #[test]
    fn v1_options_move_to_every_backup() {
        let v1 = v1_config();
        let cfg = load_value(v1.clone());
        assert_eq!(cfg.config_version, 2);
        let want: BackupOptions = serde_json::from_value(v1.clone()).unwrap();
        assert_ne!(want, BackupOptions::default());
        assert_eq!(cfg.trusted_drives["d1"].options, want);
        assert_eq!(cfg.trusted_drives["d2"].options, want);

        // Editing one backup leaves the copy older versions read as it was.
        let mut cfg = cfg;
        cfg.trusted_drives
            .get_mut("d1")
            .unwrap()
            .options
            .exclude_patterns = vec!["x".into()];
        let out = serde_json::to_value(&cfg).unwrap();
        for key in [
            "include_patterns",
            "exclude_patterns",
            "retention",
            "quick_verify",
            "deep_verify",
            "delete_oldest_when_full",
            "auto_backup_on_insert",
            "remember_passphrase",
            "reminder_days",
            "backup_interval_hours",
        ] {
            assert_eq!(out[key], v1[key], "{key}");
        }
    }

    #[test]
    fn v2_config_round_trips_and_migrates_once() {
        let mut cfg = load_value(v1_config());
        cfg.trusted_drives
            .get_mut("d2")
            .unwrap()
            .options
            .reminder_days = 30;
        let saved = serde_json::to_value(&cfg).unwrap();
        let again = load_value(saved.clone());
        assert_eq!(serde_json::to_value(&again).unwrap(), saved);
        assert_eq!(again.trusted_drives["d2"].options.reminder_days, 30);
        assert_eq!(again.trusted_drives["d1"].options.reminder_days, 3);
    }

    #[test]
    fn fresh_v2_config_has_what_v1_requires() {
        // Top-level fields 1.0/1.1 cannot start without; a downgrade reads them.
        let v = serde_json::to_value(AgentConfig::default()).unwrap();
        for key in [
            "trusted_drives",
            "backup_sources",
            "exclude_patterns",
            "retention",
            "quick_verify",
            "deep_verify",
            "auto_backup_on_insert",
            "remember_passphrase",
            "paranoid_mode",
            "restic_path",
        ] {
            assert!(v.get(key).is_some(), "{key}");
        }
        let defaults: BackupOptions = serde_json::from_value(v).unwrap();
        assert_eq!(defaults, BackupOptions::default());
    }

    #[test]
    fn cleanup_hold_round_trips_per_backup_only() {
        let mut cfg = load_value(v1_config());
        assert!(!cfg.trusted_drives["d1"].options.cleanup_hold);
        assert_eq!(cfg.trusted_drives["d1"].options.last_file_count, None);
        let options = &mut cfg.trusted_drives.get_mut("d1").unwrap().options;
        options.cleanup_hold = true;
        options.last_file_count = Some(1200);
        let saved = serde_json::to_value(&cfg).unwrap();
        assert!(saved.get("cleanup_hold").is_none());
        assert!(saved.get("last_file_count").is_none());
        let again = load_value(saved);
        assert!(again.trusted_drives["d1"].options.cleanup_hold);
        assert_eq!(
            again.trusted_drives["d1"].options.last_file_count,
            Some(1200)
        );
        assert!(!again.trusted_drives["d2"].options.cleanup_hold);
    }

    #[test]
    fn restore_test_result_is_optional_and_round_trips() {
        let mut v = serde_json::to_value(AgentConfig::default()).unwrap();
        // Written before the field existed.
        v["trusted_drives"]["d1"] = serde_json::json!({
            "drive_id": "d1", "label": null, "repository_path": ".aegis/repo",
            "repository_id": null, "last_seen_epoch": null
        });
        let mut cfg: AgentConfig = serde_json::from_value(v).unwrap();
        assert_eq!(cfg.trusted_drives["d1"].restore_test, None);
        let test = RestoreTest {
            epoch: 1_796_720_400,
            ok: false,
        };
        cfg.trusted_drives.get_mut("d1").unwrap().restore_test = Some(test);
        let back: AgentConfig =
            serde_json::from_value(serde_json::to_value(&cfg).unwrap()).unwrap();
        assert_eq!(back.trusted_drives["d1"].restore_test, Some(test));
    }

    #[test]
    fn repository_path_for_unknown_drive() {
        let config = AgentConfig::default();
        assert_eq!(
            config.repository_path_for("unknown", Path::new("/media/drive")),
            None
        );
    }

    #[test]
    fn repository_path_for_known_drive() {
        let mut config = AgentConfig::default();
        config.trusted_drives.insert(
            "drive-1".to_string(),
            TrustedDrive {
                drive_id: "drive-1".to_string(),
                label: Some("USB".to_string()),
                repository_path: "backup".to_string(),
                repository_id: None,
                last_seen_epoch: None,
                last_backup_epoch: None,
                last_backup_snapshot_id: None,
                backup_sources: None,
                file_counts: HashMap::new(),
                restore_test: None,
                options: BackupOptions::default(),
                recovery_key_id: None,
                extra: Map::new(),
            },
        );
        let path = config
            .repository_path_for("drive-1", Path::new("/media/usb"))
            .expect("should be some");
        assert_eq!(path, Path::new("/media/usb/backup"));
    }
}

pub fn ensure_marker_dir(root: &Path) -> anyhow::Result<PathBuf> {
    let path = root.join(".aegis");
    fs::create_dir_all(&path).context("create marker dir")?;
    Ok(path)
}

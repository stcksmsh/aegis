use anyhow::{anyhow, Context};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::sync::mpsc;
use tokio_util::sync::CancellationToken;
use tracing::{debug, error, info, warn};
use which::which;

#[derive(Debug, Clone)]
pub struct Restic {
    binary: PathBuf,
    /// Recorded on every snapshot; retention only ever prunes this computer's snapshots.
    pub(crate) host: String,
}

/// This computer's name, as restic would record it. `AEGIS_HOSTNAME` overrides it
/// (E2E tests simulate two computers on one machine).
fn host_name() -> String {
    std::env::var("AEGIS_HOSTNAME")
        .ok()
        .or_else(sysinfo::System::host_name)
        .filter(|h| !h.trim().is_empty())
        .unwrap_or_else(|| "aegis".to_string())
}

/// Whether two computer names are the same computer: macOS reports `Foo` on some networks and
/// `Foo.local` on others. Ignores ASCII case and one trailing `.local`; an empty name matches nothing.
pub(crate) fn same_host(a: &str, b: &str) -> bool {
    fn base(h: &str) -> &str {
        let h = h.trim();
        match h.len().checked_sub(6) {
            Some(i) if h.is_char_boundary(i) && h[i..].eq_ignore_ascii_case(".local") => &h[..i],
            _ => h,
        }
    }
    let (a, b) = (base(a), base(b));
    !a.is_empty() && a.eq_ignore_ascii_case(b)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotInfo {
    pub id: String,
    pub time: String,
    pub hostname: Option<String>,
    pub tags: Option<Vec<String>>,
    #[serde(default)]
    pub paths: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct BackupSummary {
    pub snapshot_id: Option<String>,
    pub data_added: Option<u64>,
    pub files_processed: Option<u64>,
    /// Files already in the previous backup whose content changed since.
    pub files_changed: Option<u64>,
    /// restic exit code 3: snapshot saved, but some source files were unreadable.
    pub incomplete: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SnapshotStats {
    pub total_size: u64,
    pub total_file_count: u64,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ResticSummaryLine {
    message_type: Option<String>,
    snapshot_id: Option<String>,
    data_added: Option<u64>,
    total_files_processed: Option<u64>,
    files_changed: Option<u64>,
}

/// Progress update from a single restic --json status line.
#[derive(Debug, Clone)]
pub struct BackupProgressReport {
    pub percent_done: f64,
    pub files_done: u64,
    pub total_files: u64,
    pub bytes_done: u64,
    pub total_bytes: u64,
    #[allow(dead_code)]
    pub current_file: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ResticStatusLine {
    message_type: Option<String>,
    #[serde(default)]
    percent_done: Option<f64>,
    #[serde(default)]
    total_files: Option<u64>,
    #[serde(default)]
    files_done: Option<u64>,
    #[serde(default)]
    total_bytes: Option<u64>,
    #[serde(default)]
    bytes_done: Option<u64>,
    current_file: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ResticKey {
    id: String,
    current: bool,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ResticConfig {
    id: String,
}

/// One entry from `restic ls`: a file or folder inside a snapshot.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BrowseEntry {
    pub name: String,
    /// Full snapshot-internal path (restic tree form), reusable as a browse `path` or restore `include_paths` entry.
    pub path: String,
    #[serde(rename = "type")]
    pub entry_type: String,
    pub size: Option<u64>,
    pub mtime: Option<String>,
}

#[derive(Debug, Deserialize)]
pub(crate) struct ResticLsNode {
    struct_type: Option<String>,
    name: Option<String>,
    #[serde(rename = "type")]
    node_type: Option<String>,
    path: Option<String>,
    size: Option<u64>,
    mtime: Option<String>,
}

impl Restic {
    pub fn resolve(override_path: Option<&str>) -> anyhow::Result<Self> {
        if let Some(path) = override_path {
            return Ok(Self {
                binary: PathBuf::from(path),
                host: host_name(),
            });
        }

        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                // Tauri sidecar: installed next to the main executable (also true for
                // macOS .app bundles, which place externalBin in Contents/MacOS/).
                // Named aegis-restic so the Linux .deb doesn't clash with a distro restic package.
                let sidecar = dir.join(format!("aegis-restic{}", std::env::consts::EXE_SUFFIX));
                if sidecar.exists() {
                    return Ok(Self {
                        binary: sidecar,
                        host: host_name(),
                    });
                }
            }
        }

        let which_path = which("restic").context("restic not found in PATH")?;
        Ok(Self {
            binary: which_path,
            host: host_name(),
        })
    }

    /// Tests: bundled restic (scripts/fetch-restic.sh, as in CI) or one on PATH.
    #[cfg(test)]
    pub(crate) fn for_test(host: &str) -> Option<Self> {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui/src-tauri/binaries");
        let binary = std::fs::read_dir(dir)
            .ok()
            .and_then(|rd| {
                rd.flatten().map(|e| e.path()).find(|p| {
                    p.file_name()
                        .is_some_and(|n| n.to_string_lossy().starts_with("aegis-restic-"))
                })
            })
            .or_else(|| which("restic").ok())?;
        Some(Self {
            binary,
            host: host.to_string(),
        })
    }

    pub async fn init_repo(&self, repo: &Path, passphrase: &str) -> anyhow::Result<String> {
        debug!("restic: init_repo repo={}", repo.display());
        self.run_capture(repo, passphrase, &["init".to_string()])
            .await?;
        self.repository_id(repo, passphrase).await
    }

    pub async fn repository_id(&self, repo: &Path, passphrase: &str) -> anyhow::Result<String> {
        debug!("restic: repository_id repo={}", repo.display());
        let output = self
            .run_capture(repo, passphrase, &["cat".to_string(), "config".to_string()])
            .await?;
        let config: ResticConfig =
            serde_json::from_slice(&output.stdout).context("parse restic config")?;
        Ok(config.id)
    }

    /// Run backup while streaming progress to `progress_tx`. If `cancel` is triggered (e.g. drive unplugged), the restic process is killed and an error is returned.
    #[allow(clippy::too_many_arguments)]
    pub async fn backup_with_progress(
        &self,
        repo: &Path,
        passphrase: &str,
        sources: &[PathBuf],
        includes: &[String],
        excludes: &[String],
        progress_tx: mpsc::Sender<BackupProgressReport>,
        cancel: CancellationToken,
    ) -> anyhow::Result<BackupSummary> {
        let mut args = vec![
            "backup".to_string(),
            "--json".to_string(),
            format!("--host={}", self.host),
        ];
        for include in includes {
            args.push("--include".to_string());
            args.push(include.clone());
        }
        for exclude in excludes {
            args.push("--exclude".to_string());
            args.push(exclude.clone());
        }
        if !sources.iter().any(|s| is_marked_cache(s)) {
            args.push("--exclude-caches".to_string());
        }
        args.push("--".to_string()); // sources are paths, never flags
        for source in sources {
            args.push(source.to_string_lossy().to_string());
        }

        let mut command = crate::command(&self.binary);
        command
            .arg("--repo")
            .arg(repo)
            .args(&args)
            .env("RESTIC_PASSWORD", passphrase)
            .env("RESTIC_PROGRESS_FPS", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().context("spawn restic")?;
        let stdout = child.stdout.take().context("stdout")?;
        let stderr = child.stderr.take().context("stderr")?;

        let stderr_handle = tokio::spawn(async move {
            let mut v = Vec::new();
            let _ = AsyncReadExt::read_to_end(&mut tokio::io::BufReader::new(stderr), &mut v).await;
            v
        });

        let mut summary = BackupSummary {
            snapshot_id: None,
            data_added: None,
            files_processed: None,
            files_changed: None,
            incomplete: false,
        };
        let mut last_log_percent: f64 = -1.0;
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            tokio::select! {
                _ = cancel.cancelled() => {
                    let _ = child.kill().await;
                    let _ = child.wait().await;
                    let _ = stderr_handle.await;
                    return Err(anyhow!(BACKUP_CANCELLED));
                }
                result = reader.read_line(&mut line) => {
                    let n = result?;
                    if n == 0 {
                        break;
                    }
                }
            }
            let line_trim = line.trim_end_matches('\n').trim();
            if line_trim.is_empty() {
                continue;
            }
            if let Ok(parsed) = serde_json::from_str::<ResticStatusLine>(line_trim) {
                if parsed.message_type.as_deref() == Some("status") {
                    let percent = parsed.percent_done.unwrap_or(0.0);
                    let files_done = parsed.files_done.unwrap_or(0);
                    let total_files = parsed.total_files.unwrap_or(0);
                    let bytes_done = parsed.bytes_done.unwrap_or(0);
                    let total_bytes = parsed.total_bytes.unwrap_or(0);
                    let report = BackupProgressReport {
                        percent_done: percent,
                        files_done,
                        total_files,
                        bytes_done,
                        total_bytes,
                        current_file: parsed.current_file,
                    };
                    let _ = progress_tx.send(report.clone()).await;
                    if (percent - last_log_percent >= 0.05)
                        || (percent >= 1.0 && last_log_percent < 1.0)
                    {
                        last_log_percent = percent;
                        let pct = (percent * 100.0) as u32;
                        let mb_done = bytes_done / 1_000_000;
                        let mb_total = total_bytes / 1_000_000;
                        info!(
                            "backup progress: {}% ({} / {} files, {} MB / {} MB)",
                            pct, files_done, total_files, mb_done, mb_total
                        );
                    }
                    continue;
                }
            }
            if let Ok(parsed) = serde_json::from_str::<ResticSummaryLine>(line_trim) {
                if parsed.message_type.as_deref() == Some("summary") {
                    summary.snapshot_id = parsed.snapshot_id;
                    summary.data_added = parsed.data_added;
                    summary.files_processed = parsed.total_files_processed;
                    summary.files_changed = parsed.files_changed;
                }
            }
        }

        let status = child.wait().await?;
        let stderr = stderr_handle.await?;
        if status.code() == Some(3) && summary.snapshot_id.is_some() {
            summary.incomplete = true;
            return Ok(summary);
        }
        // Exit code 12: the passphrase opens no key (e.g. it was changed on another computer).
        if status.code() == Some(12) {
            return Err(anyhow!(WRONG_PASSPHRASE));
        }
        if !status.success() {
            // stderr may name the user's files: only its meaning goes on.
            error!("restic backup failed with exit code {:?}", status.code());
            return Err(restic_error(&String::from_utf8_lossy(&stderr)));
        }
        Ok(summary)
    }

    pub async fn snapshots(
        &self,
        repo: &Path,
        passphrase: &str,
    ) -> anyhow::Result<Vec<SnapshotInfo>> {
        let output = self
            .run_capture(
                repo,
                passphrase,
                &["snapshots".to_string(), "--json".to_string()],
            )
            .await?;
        let snapshots: Vec<SnapshotInfo> =
            serde_json::from_slice(&output.stdout).context("parse snapshots")?;
        Ok(snapshots)
    }

    pub async fn snapshot_stats(
        &self,
        repo: &Path,
        passphrase: &str,
        snapshot_id: &str,
    ) -> anyhow::Result<SnapshotStats> {
        check_snapshot_id(snapshot_id)?;
        let output = self
            .run_capture(
                repo,
                passphrase,
                &[
                    "stats".to_string(),
                    "--json".to_string(),
                    snapshot_id.to_string(),
                ],
            )
            .await?;
        let stats: SnapshotStats = serde_json::from_slice(&output.stdout).context("parse stats")?;
        Ok(stats)
    }

    pub async fn check_quick(&self, repo: &Path, passphrase: &str) -> anyhow::Result<()> {
        self.run_capture(
            repo,
            passphrase,
            &["check".to_string(), "--read-data-subset=1/20".to_string()],
        )
        .await?;
        Ok(())
    }

    pub async fn check_deep(&self, repo: &Path, passphrase: &str) -> anyhow::Result<()> {
        self.run_capture(
            repo,
            passphrase,
            &["check".to_string(), "--read-data".to_string()],
        )
        .await?;
        Ok(())
    }

    /// `check_deep` that stops when `cancel` fires (the drive was unplugged).
    pub async fn check_deep_cancellable(
        &self,
        repo: &Path,
        passphrase: &str,
        cancel: CancellationToken,
    ) -> anyhow::Result<()> {
        let args = ["check".to_string(), "--read-data".to_string()];
        self.run_capture_cancellable(repo, passphrase, &args, cancel)
            .await?;
        Ok(())
    }

    pub async fn forget_prune(
        &self,
        repo: &Path,
        passphrase: &str,
        retention_args: &[String],
    ) -> anyhow::Result<()> {
        if retention_args.is_empty() {
            return Ok(());
        }
        // Only this computer's snapshots (a handover never prunes the other computer's history),
        // grouped by host alone: grouping by folders would keep a removed folder's backups forever.
        // restic's --host is exact, so name every spelling of this computer that is on the drive
        // (`Foo` and `Foo.local`), and group by nothing so the newest are kept across all of them.
        let mut hosts: Vec<String> = self
            .snapshots(repo, passphrase)
            .await?
            .into_iter()
            .filter_map(|s| s.hostname)
            .filter(|h| same_host(h, &self.host))
            .collect();
        hosts.push(self.host.clone());
        hosts.sort();
        hosts.dedup();
        let mut args = vec!["forget".to_string(), "--prune".to_string()];
        args.extend(hosts.into_iter().map(|h| format!("--host={h}")));
        args.push("--group-by=".to_string());
        args.extend(retention_args.iter().cloned());
        self.run_capture(repo, passphrase, &args).await?;
        Ok(())
    }

    pub async fn restore_cancellable(
        &self,
        repo: &Path,
        passphrase: &str,
        snapshot_id: &str,
        target: &Path,
        includes: &[String],
        cancel: CancellationToken,
    ) -> anyhow::Result<()> {
        check_snapshot_id(snapshot_id)?;
        // Restore relative to the backed-up folders' common parent, so the user gets
        // <target>/Documents/... instead of <target>/home/user/Documents/..., whether
        // restoring everything or just a few selected files/folders.
        let snapshot_paths = self
            .snapshots(repo, passphrase)
            .await?
            .into_iter()
            .find(|s| s.id == snapshot_id || s.id.starts_with(snapshot_id))
            .map(|s| s.paths)
            .unwrap_or_default();
        let subfolder = restore_subfolder(&snapshot_paths);
        let source = match &subfolder {
            Some(sub) => format!("{}:{}", snapshot_id, sub),
            None => snapshot_id.to_string(),
        };
        let mut args = vec![
            "restore".to_string(),
            source,
            // Never overwrite files already in the target folder.
            "--overwrite".to_string(),
            "never".to_string(),
            "--target".to_string(),
            target.to_string_lossy().to_string(),
        ];
        for include in includes {
            args.push("--include".to_string());
            args.push(relativize_include(include, subfolder.as_deref()));
        }
        self.run_capture_cancellable(repo, passphrase, &args, cancel)
            .await?;
        Ok(())
    }

    /// List one directory level inside a snapshot (like `ls`, not `find`): `dir` must be an
    /// absolute snapshot-internal path (restic tree form), e.g. from `browse_root` or a
    /// previous `BrowseEntry::path`.
    pub async fn ls_dir(
        &self,
        repo: &Path,
        passphrase: &str,
        snapshot_id: &str,
        dir: &str,
    ) -> anyhow::Result<Vec<BrowseEntry>> {
        check_snapshot_id(snapshot_id)?;
        // Absolute snapshot path; also stops it being read as a restic flag.
        if !dir.starts_with('/') {
            return Err(anyhow!("invalid folder"));
        }
        let output = self
            .run_capture(
                repo,
                passphrase,
                &[
                    "ls".to_string(),
                    "--json".to_string(),
                    snapshot_id.to_string(),
                    dir.to_string(),
                ],
            )
            .await?;
        let mut entries = Vec::new();
        for line in String::from_utf8_lossy(&output.stdout).lines() {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let Ok(node) = serde_json::from_str::<ResticLsNode>(line) else {
                continue;
            };
            if node.struct_type.as_deref() != Some("node") {
                continue; // the first line is the snapshot summary, not an entry
            }
            let (Some(name), Some(path)) = (node.name, node.path) else {
                continue;
            };
            if path == dir {
                continue; // `restic ls <dir>` also reports the directory itself
            }
            let is_dir = node.node_type.as_deref() == Some("dir");
            entries.push(BrowseEntry {
                name,
                path,
                entry_type: if is_dir { "dir" } else { "file" }.to_string(),
                size: if is_dir { None } else { node.size },
                mtime: node.mtime,
            });
        }
        entries.sort_by(|a, b| {
            let a_is_file = a.entry_type != "dir";
            let b_is_file = b.entry_type != "dir";
            a_is_file
                .cmp(&b_is_file)
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(entries)
    }

    /// Every regular file in a snapshot, at any depth, with the size and modification time
    /// it was backed up with. Non-empty `dirs` (snapshot paths): only the files under those.
    pub async fn ls_files(
        &self,
        repo: &Path,
        passphrase: &str,
        snapshot_id: &str,
        dirs: &[String],
    ) -> anyhow::Result<Vec<BrowseEntry>> {
        check_snapshot_id(snapshot_id)?;
        // Absolute snapshot paths; also stops one being read as a restic flag.
        if dirs.iter().any(|d| !d.starts_with('/')) {
            return Err(anyhow!("invalid folder"));
        }
        let mut args = vec!["ls".to_string(), "--json".to_string()];
        if !dirs.is_empty() {
            args.push("--recursive".to_string());
        }
        args.push(snapshot_id.to_string());
        args.extend_from_slice(dirs);
        let output = self.run_capture(repo, passphrase, &args).await?;
        Ok(String::from_utf8_lossy(&output.stdout)
            .lines()
            .filter_map(|line| serde_json::from_str::<ResticLsNode>(line.trim()).ok())
            .filter(|node| {
                node.struct_type.as_deref() == Some("node")
                    && node.node_type.as_deref() == Some("file")
            })
            .filter_map(|node| {
                Some(BrowseEntry {
                    name: node.name?,
                    path: node.path?,
                    entry_type: "file".to_string(),
                    size: node.size,
                    mtime: node.mtime,
                })
            })
            .collect())
    }

    /// Starting point for browsing a snapshot: the backed-up folders' common parent
    /// (so the root shows "Documents", "Pictures", ...), or the snapshot root if there's none.
    pub fn browse_root(paths: &[String]) -> String {
        restore_subfolder(paths).unwrap_or_else(|| "/".to_string())
    }

    /// Id of the key `passphrase` opens, and the ids of all keys of the backup.
    pub async fn keys(
        &self,
        repo: &Path,
        passphrase: &str,
    ) -> anyhow::Result<(String, Vec<String>)> {
        let output = self
            .run_capture(
                repo,
                passphrase,
                &["key".to_string(), "list".to_string(), "--json".to_string()],
            )
            .await?;
        let keys: Vec<ResticKey> =
            serde_json::from_slice(&output.stdout).context("parse key list")?;
        let current = keys
            .iter()
            .find(|k| k.current)
            .map(|k| k.id.clone())
            .context("no current key")?;
        Ok((current, keys.into_iter().map(|k| k.id).collect()))
    }

    /// Adds `new_passphrase` as another key of the backup `passphrase` opens. restic reads the
    /// new one from stdin when stdin is not a terminal: a pipe, so it is never in argv or a file.
    pub async fn add_key(
        &self,
        repo: &Path,
        passphrase: &str,
        new_passphrase: &str,
    ) -> anyhow::Result<()> {
        self.run_capture_input(
            repo,
            passphrase,
            &["key".to_string(), "add".to_string()],
            Some(new_passphrase),
        )
        .await?;
        Ok(())
    }

    pub async fn remove_key(&self, repo: &Path, passphrase: &str, id: &str) -> anyhow::Result<()> {
        check_snapshot_id(id)?;
        self.run_capture(
            repo,
            passphrase,
            &["key".to_string(), "remove".to_string(), id.to_string()],
        )
        .await?;
        Ok(())
    }

    /// Makes `new` open the backup instead of `current`: add `new`, check it opens the backup,
    /// run `after_verify` (e.g. update the keychain), and only then remove the key `current`
    /// opened. That key stays if it is `recovery_id`. A failure at any step leaves `current`
    /// working. Returns true if `current` was the recovery passphrase (kept).
    pub async fn change_passphrase(
        &self,
        repo: &Path,
        current: &str,
        new: &str,
        recovery_id: Option<&str>,
        after_verify: impl FnOnce() -> anyhow::Result<()>,
    ) -> anyhow::Result<bool> {
        let (old_id, _) = self.keys(repo, current).await?;
        self.add_key(repo, current, new).await?;
        let (new_id, _) = self.keys(repo, new).await?;
        if new_id == old_id {
            return Err(anyhow!("new passphrase opens the old key"));
        }
        after_verify()?;
        let keep = recovery_id == Some(old_id.as_str());
        if !keep {
            self.remove_key(repo, new, &old_id).await?;
        }
        Ok(keep)
    }

    /// Adds `recovery` as a key of the backup `passphrase` opens, checks it opens the backup,
    /// runs `after_verify` with the new key's id (e.g. save it in the config), and only then
    /// removes `previous` (this computer's earlier recovery key), if it is still there.
    /// If `after_verify` fails the new key is taken out again: nobody will ever see its words.
    /// If removing `previous` fails, the new key is still returned (it is saved), and
    /// `previous`, which the user has seen, keeps working, no longer tracked by the caller
    /// (which saved the new id). Returns the new key's id and
    /// whether `previous` was removed.
    pub async fn replace_recovery<F, Fut>(
        &self,
        repo: &Path,
        passphrase: &str,
        recovery: &str,
        previous: Option<&str>,
        after_verify: F,
    ) -> anyhow::Result<(String, bool)>
    where
        F: FnOnce(String) -> Fut,
        Fut: std::future::Future<Output = anyhow::Result<()>>,
    {
        self.add_key(repo, passphrase, recovery).await?;
        let (new_id, all) = self.keys(repo, recovery).await?;
        if let Err(err) = after_verify(new_id.clone()).await {
            if let Err(e) = self.remove_key(repo, passphrase, &new_id).await {
                warn!("taking out the unsaved recovery key failed: {:#}", e);
            }
            return Err(err);
        }
        let Some(previous) = previous.filter(|p| *p != new_id && all.iter().any(|id| id == p))
        else {
            return Ok((new_id, false));
        };
        if let Err(e) = self.remove_key(repo, recovery, previous).await {
            warn!("removing the earlier recovery key failed: {:#}", e);
            return Ok((new_id, false));
        }
        Ok((new_id, true))
    }

    async fn run_capture(
        &self,
        repo: &Path,
        passphrase: &str,
        args: &[String],
    ) -> anyhow::Result<std::process::Output> {
        self.run_capture_input(repo, passphrase, args, None).await
    }

    /// `input` goes to restic's stdin (then closed); without it stdin is empty.
    async fn run_capture_input(
        &self,
        repo: &Path,
        passphrase: &str,
        args: &[String],
        input: Option<&str>,
    ) -> anyhow::Result<std::process::Output> {
        let mut command = crate::command(&self.binary);
        command
            .arg("--repo")
            .arg(repo)
            .args(args)
            // Passphrase is provided via env to avoid CLI args and logs.
            .env("RESTIC_PASSWORD", passphrase)
            .env("RESTIC_PROGRESS_FPS", "0")
            .stdin(if input.is_some() {
                Stdio::piped()
            } else {
                Stdio::null()
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().context("spawn restic")?;
        if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
            // restic may exit before reading (e.g. wrong passphrase): its exit status below
            // says why, so a closed pipe is not the error to report.
            if let Err(err) = stdin.write_all(input.as_bytes()).await {
                if err.kind() != std::io::ErrorKind::BrokenPipe {
                    return Err(anyhow!("write to restic: {}", err.kind()));
                }
            }
        }
        let output = child.wait_with_output().await?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stdout = String::from_utf8_lossy(&output.stdout);
            error!(
                "restic: command failed args={:?} status={:?} stdout={} stderr={}",
                args,
                output.status.code(),
                stdout.trim(),
                stderr.trim()
            );
            return Err(restic_error(&stderr));
        }
        Ok(output)
    }

    async fn run_capture_cancellable(
        &self,
        repo: &Path,
        passphrase: &str,
        args: &[String],
        cancel: CancellationToken,
    ) -> anyhow::Result<std::process::Output> {
        let mut command = crate::command(&self.binary);
        command
            .arg("--repo")
            .arg(repo)
            .args(args)
            .env("RESTIC_PASSWORD", passphrase)
            .env("RESTIC_PROGRESS_FPS", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().context("spawn restic")?;
        let mut stdout = child.stdout.take().context("capture stdout")?;
        let mut stderr = child.stderr.take().context("capture stderr")?;

        let stdout_task = tokio::spawn(async move {
            let mut buffer = Vec::new();
            stdout.read_to_end(&mut buffer).await?;
            Ok::<Vec<u8>, std::io::Error>(buffer)
        });
        let stderr_task = tokio::spawn(async move {
            let mut buffer = Vec::new();
            stderr.read_to_end(&mut buffer).await?;
            Ok::<Vec<u8>, std::io::Error>(buffer)
        });

        tokio::select! {
            status = child.wait() => {
                let status = status?;
                let stdout = stdout_task.await.context("join stdout task")??;
                let stderr = stderr_task.await.context("join stderr task")??;
                let output = std::process::Output { status, stdout, stderr };
                if !output.status.success() {
                    return Err(restic_error(&String::from_utf8_lossy(&output.stderr)));
                }
                Ok(output)
            }
            _ = cancel.cancelled() => {
                let _ = child.kill().await;
                let _ = child.wait().await;
                stdout_task.abort();
                stderr_task.abort();
                Err(anyhow!("restic cancelled"))
            }
        }
    }
}

/// Common parent of snapshot `paths`, in restic's tree form (`C:\\x` → `/C/x`).
/// None if it would be the root (nothing to strip).
pub(crate) fn restore_subfolder(paths: &[String]) -> Option<String> {
    let mut common: Option<Vec<String>> = None;
    for path in paths {
        let tree = to_tree_path(path);
        let mut parts: Vec<String> = tree
            .split('/')
            .filter(|p| !p.is_empty())
            .map(String::from)
            .collect();
        parts.pop(); // keep the backed-up folder's own name
        common = Some(match common {
            None => parts,
            Some(c) => c
                .into_iter()
                .zip(parts)
                .take_while(|(a, b)| a == b)
                .map(|(a, _)| a)
                .collect(),
        });
    }
    let common = common?;
    (!common.is_empty()).then(|| format!("/{}", common.join("/")))
}

/// True when a picked source is itself marked as a cache: restic would then leave out what the
/// user chose, so the run skips no caches at all. Restic looks only at an entry's own folder,
/// so a source deeper below a marked folder needs nothing.
fn is_marked_cache(source: &Path) -> bool {
    let dir = match source.parent() {
        Some(parent) if source.is_file() => parent,
        _ => source,
    };
    dir.join("CACHEDIR.TAG").exists()
}

/// Turn a full snapshot-internal path into a `--include` pattern for a `snap:subfolder`
/// restore: made relative to `subfolder` (restic matches `--include` against the
/// subfolder-relative path, not the full snapshot path), and with glob characters
/// escaped so filenames containing `*`, `?` or `[` are matched literally, not as patterns.
fn relativize_include(path: &str, subfolder: Option<&str>) -> String {
    let rel = match subfolder {
        Some(sub) => match path.strip_prefix(sub) {
            Some(rest) if !rest.is_empty() => rest,
            Some(_) => "/", // include path is the subfolder itself
            None => path,   // doesn't share the subfolder prefix; pass through defensively
        },
        None => path,
    };
    escape_glob(rel)
}

/// Makes `*`, `?` and `[` literal for restic's `--include` glob matcher by wrapping them
/// in a character class (`[*]`). Backslash escaping is not used: on Windows Go's matcher
/// treats `\` as a path separator, not an escape.
fn escape_glob(pattern: &str) -> String {
    let mut out = String::with_capacity(pattern.len());
    for c in pattern.chars() {
        match c {
            '*' | '?' | '[' => {
                out.push('[');
                out.push(c);
                out.push(']');
            }
            '\\' if cfg!(unix) => out.push_str("\\\\"),
            _ => out.push(c),
        }
    }
    out
}

fn to_tree_path(path: &str) -> String {
    let b = path.as_bytes();
    if b.len() >= 2 && b[1] == b':' && b[0].is_ascii_alphabetic() {
        format!("/{}{}", &path[..1], path[2..].replace('\\', "/"))
    } else {
        path.to_string()
    }
}

/// Snapshot IDs come from the UI and become restic arguments: allow hex only,
/// so a value like `--password-command=...` can never be parsed as a flag.
fn check_snapshot_id(id: &str) -> anyhow::Result<()> {
    if !id.is_empty() && id.len() <= 64 && id.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(anyhow!("invalid backup id"))
    }
}

pub const WRONG_PASSPHRASE: &str = "Wrong passphrase. Passphrases are case-sensitive.";

/// The backup was cancelled (drive unplugged or stopped by the user) before it finished.
pub const BACKUP_CANCELLED: &str = "backup cancelled (drive disconnected or stopped)";

/// The drive refuses writes (write-protected, or opened read-only by the computer).
pub const DRIVE_READ_ONLY: &str = "The drive can't be written to.";
/// No space left on the drive.
pub const DRIVE_FULL: &str = "The drive is full.";

fn restic_error(stderr: &str) -> anyhow::Error {
    // The system's own words, as restic passes them on: Linux and macOS, then Windows.
    let lower = stderr.to_lowercase();
    let says = |words: &[&str]| words.iter().any(|w| lower.contains(w));
    if stderr.contains("wrong password") {
        anyhow!(WRONG_PASSPHRASE)
    } else if says(&[
        "read-only file system",
        "write protected",
        "write-protected",
    ]) {
        anyhow!(DRIVE_READ_ONLY)
    } else if says(&["no space left on device", "not enough space on the disk"]) {
        anyhow!(DRIVE_FULL)
    } else {
        anyhow!("restic failed: {}", stderr.trim())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn same_host_ignores_case_and_local() {
        use super::same_host;
        assert!(same_host("Foo", "Foo"));
        assert!(same_host("Foo", "fOO"));
        assert!(same_host("Foo", "Foo.local"));
        assert!(same_host("foo.LOCAL", "Foo"));
        assert!(same_host("Foo.local", "foo.local"));
        assert!(!same_host("Foo", "Foobar"));
        assert!(!same_host("Foo", "Foo.lan"));
        assert!(!same_host("Foo.local.local", "Foo"));
        assert!(!same_host("", ""));
        assert!(!same_host(".local", ""));
        assert!(!same_host("", "Foo"));
    }

    #[test]
    fn snapshot_id_must_be_hex() {
        assert!(check_snapshot_id("2b343a70").is_ok());
        assert!(check_snapshot_id("--password-command=calc").is_err());
        assert!(check_snapshot_id("").is_err());
        assert!(check_snapshot_id("latest").is_err());
    }

    #[test]
    fn restore_subfolder_strips_common_parent() {
        let p = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            restore_subfolder(&p(&["/home/u/Documents", "/home/u/Pictures"])),
            Some("/home/u".into())
        );
        assert_eq!(
            restore_subfolder(&p(&["C:\\Users\\u\\Documents"])),
            Some("/C/Users/u".into())
        );
        assert_eq!(restore_subfolder(&p(&["/home/u/Docs", "/mnt/x"])), None);
        assert_eq!(restore_subfolder(&p(&["/Docs"])), None);
        assert_eq!(restore_subfolder(&[]), None);
    }

    #[test]
    fn relativize_include_strips_subfolder_and_escapes_globs() {
        assert_eq!(
            relativize_include("/home/u/Documents/a.txt", Some("/home/u")),
            "/Documents/a.txt"
        );
        assert_eq!(
            relativize_include("/home/u/w[eird]/star*.txt", Some("/home/u")),
            "/w[[]eird]/star[*].txt"
        );
        // Include path equal to the subfolder itself: restore everything under it.
        assert_eq!(relativize_include("/home/u", Some("/home/u")), "/");
        // No common subfolder: pass the full path through, still escaped.
        assert_eq!(
            relativize_include("/home/u/a?.txt", None),
            "/home/u/a[?].txt"
        );
    }

    #[test]
    fn wrong_password_maps_to_friendly_error() {
        let err = restic_error("Fatal: wrong password or no key found\n");
        assert_eq!(err.to_string(), WRONG_PASSPHRASE);
        assert!(restic_error("Fatal: disk full")
            .to_string()
            .contains("disk full"));
    }

    #[test]
    fn drive_problems_get_plain_errors() {
        for stderr in [
            "Fatal: unable to save snapshot: open /media/u/X/.aegis/repo/data/ab: read-only file system",
            "Save(<data/ab>) returned error: The media is write protected.",
        ] {
            assert_eq!(restic_error(stderr).to_string(), DRIVE_READ_ONLY, "{stderr}");
        }
        for stderr in [
            "Fatal: write /media/u/X/.aegis/repo/data/ab: no space left on device",
            "Save(<data/ab>) returned error: There is not enough space on the disk.",
        ] {
            assert_eq!(restic_error(stderr).to_string(), DRIVE_FULL, "{stderr}");
        }
    }

    use super::*;

    #[test]
    fn parse_restic_status_line() {
        let json = r#"{"message_type":"status","percent_done":0.5,"total_files":100,"files_done":50,"total_bytes":1000,"bytes_done":500,"current_file":"/some/file"}"#;
        let parsed: ResticStatusLine = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.message_type.as_deref(), Some("status"));
        assert_eq!(parsed.percent_done, Some(0.5));
        assert_eq!(parsed.total_files, Some(100));
        assert_eq!(parsed.files_done, Some(50));
        assert_eq!(parsed.bytes_done, Some(500));
        assert_eq!(parsed.total_bytes, Some(1000));
        assert_eq!(parsed.current_file.as_deref(), Some("/some/file"));
    }

    #[test]
    fn parse_restic_summary_line() {
        let json = r#"{"message_type":"summary","snapshot_id":"abc123","data_added":1024,"files_new":2,"files_changed":7,"files_unmodified":33,"total_files_processed":42}"#;
        let parsed: ResticSummaryLine = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.message_type.as_deref(), Some("summary"));
        assert_eq!(parsed.snapshot_id.as_deref(), Some("abc123"));
        assert_eq!(parsed.data_added, Some(1024));
        assert_eq!(parsed.total_files_processed, Some(42));
        assert_eq!(parsed.files_changed, Some(7));
    }

    #[test]
    fn parse_restic_config() {
        let json = r#"{"id":"abc123def456"}"#;
        let parsed: ResticConfig = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.id, "abc123def456");
    }

    #[test]
    fn parse_status_line_minimal() {
        let json = r#"{"message_type":"status"}"#;
        let parsed: ResticStatusLine = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.percent_done, None);
        assert_eq!(parsed.files_done, None);
    }

    #[tokio::test]
    async fn retention_never_prunes_another_computers_snapshots() {
        let Some(restic) = Restic::for_test("laptop") else {
            eprintln!("skipping: no restic binary (run scripts/fetch-restic.sh)");
            return;
        };
        let work = std::env::temp_dir().join(format!("aegis-retention-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        let (repo, src) = (work.join("repo"), work.join("src"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("f.txt"), "x").unwrap();
        let pass = "retention-test-pass";
        let as_host = |host: &str| Restic {
            host: host.to_string(),
            ..restic.clone()
        };

        as_host("laptop").init_repo(&repo, pass).await.unwrap();
        let other = work.join("other");
        std::fs::create_dir_all(&other).unwrap();
        // The laptop's last backup has a different folder set (a folder was removed/added).
        let runs = [
            ("laptop", &other),
            ("office", &src),
            ("office", &src),
            ("laptop", &src),
            ("laptop", &src),
            ("Laptop.local", &src),
        ];
        for (host, folder) in runs {
            let (tx, rx) = mpsc::channel(1);
            drop(rx);
            as_host(host)
                .backup_with_progress(
                    &repo,
                    pass,
                    std::slice::from_ref(folder),
                    &[],
                    &[],
                    tx,
                    CancellationToken::new(),
                )
                .await
                .unwrap();
        }
        let keep_one = ["--keep-last".to_string(), "1".to_string()];
        as_host("laptop")
            .forget_prune(&repo, pass, &keep_one)
            .await
            .unwrap();

        let snaps = as_host("laptop").snapshots(&repo, pass).await.unwrap();
        let count = |h: &str| {
            snaps
                .iter()
                .filter(|s| s.hostname.as_deref() == Some(h))
                .count()
        };
        // `Laptop.local` is this computer too: the newest of both spellings is the one kept.
        assert_eq!(count("laptop") + count("Laptop.local"), 1);
        assert_eq!(count("Laptop.local"), 1);
        assert_eq!(count("office"), 2);
        let _ = std::fs::remove_dir_all(&work);
    }

    const CACHE_TAG: &str = "Signature: 8a477f597d28d172789f06886806bc55\n";

    /// Writes `files` under a new folder, backs up `source` (relative to it) and returns the
    /// snapshot's file paths. None without a restic binary.
    async fn backed_up(name: &str, files: &[(&str, &str)], source: &str) -> Option<Vec<String>> {
        let Some(restic) = Restic::for_test("laptop") else {
            eprintln!("skipping: no restic binary (run scripts/fetch-restic.sh)");
            return None;
        };
        let work = std::env::temp_dir().join(format!("aegis-cache-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&work);
        for (file, content) in files {
            let path = work.join("src").join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, content).unwrap();
        }
        let (repo, pass) = (work.join("repo"), "cache-test-pass");
        restic.init_repo(&repo, pass).await.unwrap();
        let sources = [work.join("src").join(source)];
        let (tx, rx) = mpsc::channel(1);
        drop(rx);
        let cancel = CancellationToken::new();
        let summary = restic
            .backup_with_progress(&repo, pass, &sources, &[], &[], tx, cancel)
            .await
            .unwrap();
        let listed = restic
            .ls_files(&repo, pass, &summary.snapshot_id.unwrap(), &[])
            .await
            .unwrap();
        let _ = std::fs::remove_dir_all(&work);
        Some(listed.into_iter().map(|e| e.path).collect())
    }

    fn has(listed: &[String], file: &str) -> bool {
        listed.iter().any(|p| p.ends_with(&format!("/src/{file}")))
    }

    #[tokio::test]
    async fn backup_leaves_out_marked_caches_and_keeps_the_rest_of_a_project() {
        let files = [
            ("proj/target/CACHEDIR.TAG", CACHE_TAG),
            ("proj/target/obj.o", "o"),
            ("proj/.gitignore", "local.ini\ntarget\n"),
            ("proj/.git/HEAD", "ref: refs/heads/main\n"),
            ("proj/local.ini", "key=1"),
        ];
        let Some(listed) = backed_up("skip", &files, "proj").await else {
            return;
        };
        assert!(!has(&listed, "proj/target/obj.o"), "{listed:?}");
        for kept in ["proj/.gitignore", "proj/.git/HEAD", "proj/local.ini"] {
            assert!(has(&listed, kept), "{kept}: {listed:?}");
        }
    }

    #[tokio::test]
    async fn a_chosen_folder_that_is_marked_or_inside_a_marked_one_is_backed_up() {
        let files = [
            ("target/CACHEDIR.TAG", CACHE_TAG),
            ("target/obj.o", "o"),
            ("target/sub/kept.txt", "k"),
        ];
        for (name, source, expected) in [
            ("marked", "target", "target/obj.o"),
            ("below", "target/sub", "target/sub/kept.txt"),
            ("file", "target/obj.o", "target/obj.o"),
        ] {
            let Some(listed) = backed_up(name, &files, source).await else {
                return;
            };
            assert!(has(&listed, expected), "{source}: {listed:?}");
        }
    }

    #[tokio::test]
    async fn a_cache_tag_without_the_signature_skips_nothing() {
        let files = [
            ("proj/notes/CACHEDIR.TAG", "my own notes"),
            ("proj/notes/a.txt", "a"),
        ];
        let Some(listed) = backed_up("unsigned", &files, "proj").await else {
            return;
        };
        assert!(has(&listed, "proj/notes/a.txt"), "{listed:?}");
    }

    /// A fresh backup opened by `pass`, in its own folder.
    async fn key_test_repo(name: &str, pass: &str) -> Option<(Restic, PathBuf)> {
        let Some(restic) = Restic::for_test("laptop") else {
            eprintln!("skipping: no restic binary (run scripts/fetch-restic.sh)");
            return None;
        };
        let repo = std::env::temp_dir().join(format!("aegis-keys-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&repo);
        restic.init_repo(&repo, pass).await.unwrap();
        Some((restic, repo))
    }

    async fn opens(restic: &Restic, repo: &Path, pass: &str) -> bool {
        match restic.keys(repo, pass).await {
            Ok(_) => true,
            Err(e) if e.to_string() == WRONG_PASSPHRASE => false,
            Err(e) => panic!("{e:#}"),
        }
    }

    #[tokio::test]
    async fn change_adds_verifies_then_removes_and_a_failed_check_removes_nothing() {
        let Some((restic, repo)) = key_test_repo("change", "old everyday").await else {
            return;
        };
        // restic takes only the first line as the new key, so "two\nlines" can't open it.
        let mut ran = false;
        let err = restic
            .change_passphrase(&repo, "old everyday", "two\nlines", None, || {
                ran = true;
                Ok(())
            })
            .await;
        assert!(err.is_err());
        assert!(!ran, "nothing runs after a failed check");
        assert!(opens(&restic, &repo, "old everyday").await);

        // Failing after the check (the keychain) still removes nothing.
        let err = restic
            .change_passphrase(&repo, "old everyday", "new everyday", None, || {
                Err(anyhow!("keychain"))
            })
            .await;
        assert!(err.is_err());
        assert!(opens(&restic, &repo, "old everyday").await);
        assert!(opens(&restic, &repo, "new everyday").await);

        let kept = restic
            .change_passphrase(&repo, "old everyday", "newer everyday", None, || Ok(()))
            .await
            .unwrap();
        assert!(!kept);
        assert!(!opens(&restic, &repo, "old everyday").await);
        assert!(opens(&restic, &repo, "newer everyday").await);

        // Another computer still remembers the old one: its backup says the passphrase is
        // wrong, so the plug-in backup forgets it and asks (usb.rs).
        let (tx, rx) = mpsc::channel(1);
        drop(rx);
        let src = repo.with_extension("src");
        std::fs::create_dir_all(&src).unwrap();
        let err = restic
            .backup_with_progress(
                &repo,
                "old everyday",
                std::slice::from_ref(&src),
                &[],
                &[],
                tx,
                CancellationToken::new(),
            )
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), WRONG_PASSPHRASE);
        let _ = std::fs::remove_dir_all(&src);
        let _ = std::fs::remove_dir_all(&repo);
    }

    #[tokio::test]
    async fn change_never_removes_the_recovery_key() {
        let Some((restic, repo)) = key_test_repo("keep", "everyday one").await else {
            return;
        };
        let (recovery_id, _) = restic
            .replace_recovery(&repo, "everyday one", "recovery words", None, |_| async {
                Ok(())
            })
            .await
            .unwrap();
        // The recovery passphrase typed as the current one: kept, the new one added.
        let kept = restic
            .change_passphrase(
                &repo,
                "recovery words",
                "everyday two",
                Some(&recovery_id),
                || Ok(()),
            )
            .await
            .unwrap();
        assert!(kept);
        assert!(opens(&restic, &repo, "recovery words").await);
        assert!(opens(&restic, &repo, "everyday two").await);
        // The everyday passphrase changed: the recovery one still opens the backup.
        restic
            .change_passphrase(
                &repo,
                "everyday two",
                "everyday three",
                Some(&recovery_id),
                || Ok(()),
            )
            .await
            .unwrap();
        assert!(!opens(&restic, &repo, "everyday two").await);
        assert!(opens(&restic, &repo, "everyday three").await);
        assert!(opens(&restic, &repo, "recovery words").await);
        let _ = std::fs::remove_dir_all(&repo);
    }

    #[tokio::test]
    async fn new_recovery_replaces_only_this_computers_recovery_key() {
        let Some((restic, repo)) = key_test_repo("recovery", "everyday").await else {
            return;
        };
        let (mine, replaced) = restic
            .replace_recovery(&repo, "everyday", "recovery one", None, |_| async {
                Ok(())
            })
            .await
            .unwrap();
        assert!(!replaced);
        // Another computer's recovery key: unknown here.
        restic
            .replace_recovery(&repo, "everyday", "their recovery", None, |_| async {
                Ok(())
            })
            .await
            .unwrap();
        let (newer, replaced) = restic
            .replace_recovery(&repo, "everyday", "recovery two", Some(&mine), |_| async {
                Ok(())
            })
            .await
            .unwrap();
        assert!(replaced);
        assert_ne!(newer, mine);
        assert!(!opens(&restic, &repo, "recovery one").await);
        assert!(opens(&restic, &repo, "recovery two").await);
        assert!(opens(&restic, &repo, "their recovery").await);
        assert!(opens(&restic, &repo, "everyday").await);
        // The earlier key is already gone: nothing to replace, no error.
        let (_, replaced) = restic
            .replace_recovery(
                &repo,
                "everyday",
                "recovery three",
                Some(&mine),
                |_| async { Ok(()) },
            )
            .await
            .unwrap();
        assert!(!replaced);
        let _ = std::fs::remove_dir_all(&repo);
    }

    #[tokio::test]
    async fn recovery_is_saved_before_the_earlier_one_goes_and_a_failed_save_removes_nothing() {
        let Some((restic, repo)) = key_test_repo("recovery-order", "everyday").await else {
            return;
        };
        let (first, _) = restic
            .replace_recovery(&repo, "everyday", "recovery one", None, |_| async {
                Ok(())
            })
            .await
            .unwrap();
        // Saving fails: the earlier recovery key stays, the unsaved new one is taken out.
        let err = restic
            .replace_recovery(&repo, "everyday", "recovery two", Some(&first), |_| async {
                Err(anyhow!("config"))
            })
            .await;
        assert!(err.is_err());
        assert!(opens(&restic, &repo, "recovery one").await);
        assert!(!opens(&restic, &repo, "recovery two").await);
        // The save sees the new key while the earlier one still opens the backup.
        let mut earlier_opened_at_save = false;
        let (newer, replaced) = restic
            .replace_recovery(&repo, "everyday", "recovery three", Some(&first), |id| {
                let (restic, repo) = (&restic, &repo);
                let flag = &mut earlier_opened_at_save;
                async move {
                    assert_eq!(restic.keys(repo, "recovery three").await?.0, id);
                    *flag = opens(restic, repo, "recovery one").await;
                    Ok(())
                }
            })
            .await
            .unwrap();
        assert!(earlier_opened_at_save);
        assert!(replaced);
        assert_ne!(newer, first);
        assert!(!opens(&restic, &repo, "recovery one").await);
        assert!(opens(&restic, &repo, "recovery three").await);
        // restic stops before reading the new passphrase: still reported as a wrong one.
        let err = restic
            .add_key(&repo, "not the passphrase", "some new words")
            .await
            .unwrap_err();
        assert_eq!(err.to_string(), WRONG_PASSPHRASE);
        let _ = std::fs::remove_dir_all(&repo);
    }
}

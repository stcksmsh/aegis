//! "Check that restore works": gets a few backed-up files back into a fresh folder under this
//! computer's temp folder, compares them with the originals, and removes the folder again.
//! Originals are only read; nothing is written anywhere but that folder.

use crate::config::RestoreTest;
use crate::logging::Redact;
use crate::restic::{restore_subfolder, BrowseEntry, Restic};
use crate::state::SharedState;
use anyhow::Context;
use rand::rngs::OsRng;
use rand::seq::SliceRandom;
use rand::Rng;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use tokio_util::sync::CancellationToken;
use tracing::{info, warn};

/// How many files are compared.
const PICK: usize = 3;
/// Files up to this size are preferred, so the check stays quick.
const SMALL: u64 = 10 * 1024 * 1024;
/// Name prefix of the temp folder the files are restored into.
pub const DIR_PREFIX: &str = "aegis-restore-test-";

/// A backed-up file chosen for the check, and its original on this computer if it is unchanged
/// since the backup (None: only for a backup made elsewhere, compared by size).
#[derive(Debug, Clone)]
struct Picked {
    entry: BrowseEntry,
    original: Option<PathBuf>,
}

/// What a check came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checked {
    /// Files were compared; the result is recorded on the backup.
    Done(RestoreTest),
    /// The backup holds no files.
    NoFiles,
    /// Every original changed since the backup (or can't be read): nothing to compare.
    Changed,
    /// The drive was unplugged or the check was stopped.
    Stopped,
}

/// A check that failed because of this computer (no room in its temp folder), not the drive.
#[derive(Debug)]
pub struct LocalProblem;

impl std::fmt::Display for LocalProblem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the restore check could not write to this computer's temp folder")
    }
}

/// What the files in a backup came to.
#[derive(Debug, PartialEq, Eq)]
enum Found {
    Compared(bool),
    NoFiles,
    Changed,
}

/// Runs the check on backup `drive_id`, whose entry in `restore_tests` the caller added; records
/// the result on the backup and removes the entry. `snapshot`: the version to check (None: the
/// newest one of this computer, else the newest). Err with LocalProblem: nothing recorded.
pub async fn run(
    state: SharedState,
    drive_id: String,
    mount: PathBuf,
    passphrase: String,
    snapshot: Option<String>,
) -> anyhow::Result<Checked> {
    let Some(cancel) = state.read().await.restore_tests.get(&drive_id).cloned() else {
        return Ok(Checked::Stopped);
    };
    let outcome = check_backup(&state, &drive_id, &mount, &passphrase, snapshot, &cancel).await;
    let mut guard = state.write().await;
    release(&mut guard.restore_tests, &drive_id, &cancel);
    let ok = match outcome {
        Ok(Some(Ok(Found::Compared(ok)))) => ok,
        Ok(Some(Ok(Found::NoFiles))) => return Ok(Checked::NoFiles),
        Ok(Some(Ok(Found::Changed))) => {
            info!("restore check: every original changed since the backup");
            return Ok(Checked::Changed);
        }
        Ok(Some(Err(err))) => {
            if err.to_string() == crate::restic::WRONG_PASSPHRASE
                || err.downcast_ref::<LocalProblem>().is_some()
            {
                return Err(err);
            }
            warn!("restore check failed: {}", Redact::new(err));
            false
        }
        Ok(None) => return Ok(Checked::Stopped),
        Err(err) => return Err(err),
    };
    info!("restore check: ok={ok}");
    let result = RestoreTest {
        epoch: SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        ok,
    };
    if let Some(drive) = guard.config.trusted_drives.get_mut(&drive_id) {
        drive.restore_test = Some(result);
        if let Err(err) = guard.config.save() {
            warn!(
                "saving the restore check result failed: {}",
                Redact::new(err)
            );
        }
    } else if let Some(drive) = guard.config.restore_drives.get_mut(&drive_id) {
        drive.restore_test = Some(result);
    }
    Ok(Checked::Done(result))
}

/// Removes the check's mark on `drive_id` unless it is no longer its own: whoever stops a check
/// (unplug, forget) cancels its token and removes the mark, and a newer check may have set one
/// since.
fn release(
    tests: &mut HashMap<String, CancellationToken>,
    drive_id: &str,
    mine: &CancellationToken,
) {
    if !mine.is_cancelled() {
        tests.remove(drive_id);
    }
}

/// Removes check folders an agent left behind when it stopped mid-check: only folders directly
/// under `dir` whose name starts with DIR_PREFIX.
pub fn sweep_leftovers(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let ours = entry
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with(DIR_PREFIX));
        // file_type doesn't follow links: a link named like ours is left alone.
        if ours && entry.file_type().is_ok_and(|t| t.is_dir()) {
            if let Err(err) = std::fs::remove_dir_all(entry.path()) {
                warn!(
                    "could not remove restore check folder {}: {err}",
                    entry.path().display()
                );
            }
        }
    }
}

/// Err: the check couldn't start. Ok(None): the drive was unplugged or the check stopped.
/// Ok(Some(Err)): reading the backup failed while the drive stayed plugged in, or this computer
/// had no room (LocalProblem).
async fn check_backup(
    state: &SharedState,
    drive_id: &str,
    mount: &Path,
    passphrase: &str,
    snapshot: Option<String>,
    cancel: &CancellationToken,
) -> anyhow::Result<Option<anyhow::Result<Found>>> {
    // Never next to a backup on the same drive.
    let _turn = crate::backup::drive_turn(mount).lock_owned().await;
    let config = state.read().await.config.clone();
    let drive = config.restorable(drive_id).context("unknown backup")?;
    let restic = Restic::resolve(config.restic_path.as_deref()).context("resolve restic")?;
    let repo = mount.join(&drive.repository_path);
    let made_here = config.trusted_drives.contains_key(drive_id);
    let outcome = check(
        &restic,
        &repo,
        passphrase,
        snapshot.as_deref(),
        made_here,
        cancel,
    )
    .await;
    let unplugged = cancel.is_cancelled() || !repo.join("config").exists();
    Ok(match outcome {
        _ if unplugged => None,
        found => Some(found),
    })
}

async fn check(
    restic: &Restic,
    repo: &Path,
    passphrase: &str,
    snapshot: Option<&str>,
    made_here: bool,
    cancel: &CancellationToken,
) -> anyhow::Result<Found> {
    let snapshots = restic.snapshots(repo, passphrase).await?;
    let found = match snapshot {
        Some(id) => snapshots.iter().find(|s| s.id.starts_with(id)),
        None => snapshots
            .iter()
            .rev()
            .find(|s| {
                s.hostname
                    .as_deref()
                    .is_some_and(|h| crate::restic::same_host(h, &restic.host))
            })
            .or(snapshots.last()),
    };
    let Some(snap) = found else {
        return Ok(Found::NoFiles);
    };
    let files = restic.ls_files(repo, passphrase, &snap.id, &[]).await?;
    if files.is_empty() {
        return Ok(Found::NoFiles);
    }
    let picked = tokio::task::spawn_blocking(move || pick(files, made_here))
        .await
        .context("pick files")?;
    if picked.is_empty() {
        return Ok(Found::Changed);
    }
    let subfolder = restore_subfolder(&snap.paths);
    let includes: Vec<String> = picked.iter().map(|p| p.entry.path.clone()).collect();
    let compared = restore_and_compare(picked, subfolder, |dir| async move {
        restic
            .restore_cancellable(repo, passphrase, &snap.id, &dir, &includes, cancel.clone())
            .await
    })
    .await?;
    Ok(compared.map_or(Found::Changed, Found::Compared))
}

/// Up to PICK files, chosen at random with the OS's randomness: small ones first, from
/// different folders where there are several. A file is only taken if its original is unchanged
/// since the backup; for a backup made on another computer (`made_here` false) any file is.
fn pick(mut files: Vec<BrowseEntry>, made_here: bool) -> Vec<Picked> {
    files.shuffle(&mut OsRng);
    // Stable: small files first, each group still in random order.
    files.sort_by_key(|f| f.size.is_none_or(|s| s > SMALL));
    let folder = |path: &str| path.rsplit_once('/').map(|(dir, _)| dir.to_string());
    let mut picked: Vec<Picked> = Vec::new();
    for spread in [true, false] {
        for file in &files {
            if picked.len() == PICK {
                return picked;
            }
            let taken = |p: &Picked| {
                p.entry.path == file.path || (spread && folder(&p.entry.path) == folder(&file.path))
            };
            if picked.iter().any(taken) {
                continue;
            }
            let original = local_path(&file.path);
            if unchanged(&original, file) {
                picked.push(Picked {
                    entry: file.clone(),
                    original: Some(original),
                });
            } else if !made_here && file.size.is_some() {
                picked.push(Picked {
                    entry: file.clone(),
                    original: None,
                });
            }
        }
    }
    picked
}

/// The file at `path` has the size and modification time the backup recorded for it.
fn unchanged(path: &Path, file: &BrowseEntry) -> bool {
    let Ok(meta) = std::fs::metadata(path) else {
        return false;
    };
    let recorded = file.mtime.as_deref().and_then(parse_time);
    let modified = meta
        .modified()
        .ok()
        .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
        .map(|d| (d.as_secs() as i64, d.subsec_nanos()));
    meta.is_file() && Some(meta.len()) == file.size && recorded.is_some() && recorded == modified
}

/// Makes `dir` readable by this user only where the temp folder is shared (Linux `/tmp`), so
/// others can't list the restored file names.
fn private_dir(dir: &Path) -> std::io::Result<()> {
    let builder = &mut std::fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(builder, 0o700);
    builder.create(dir)
}

/// Restores into a new folder under the temp folder (via `restore`), compares, and removes the
/// folder whatever happened. Ok(None): no file could be compared. A folder that can't be made, or
/// a restore that ran out of room on this computer, is a LocalProblem.
async fn restore_and_compare<F, Fut>(
    picked: Vec<Picked>,
    subfolder: Option<String>,
    restore: F,
) -> anyhow::Result<Option<bool>>
where
    F: FnOnce(PathBuf) -> Fut,
    Fut: Future<Output = anyhow::Result<()>>,
{
    let dir = std::env::temp_dir().join(format!("{DIR_PREFIX}{:016x}", OsRng.gen::<u64>()));
    private_dir(&dir)
        .context("create restore check folder")
        .context(LocalProblem)?;
    let outcome = match restore(dir.clone()).await {
        Ok(()) => {
            let at = dir.clone();
            tokio::task::spawn_blocking(move || compare(&at, &picked, subfolder.as_deref()))
                .await
                .context("compare files")
        }
        Err(err) if out_of_room(&err) => Err(err.context(LocalProblem)),
        Err(err) => Err(err),
    };
    if let Err(err) = std::fs::remove_dir_all(&dir) {
        warn!(
            "could not remove restore check folder {}: {err}",
            dir.display()
        );
    }
    outcome
}

/// Restic's (Go's) words for a full disk on Linux, macOS and Windows. Only the temp folder is
/// written during a check, so a full disk is this computer's.
fn out_of_room(err: &anyhow::Error) -> bool {
    let text = format!("{err:#}").to_lowercase();
    text.contains("no space left on device") || text.contains("not enough space on the disk")
}

/// Compares each restored file with its original (or, without one, its recorded size). An
/// original that can't be read, or that changed while the check ran, is left out. None: nothing
/// was compared.
fn compare(dir: &Path, picked: &[Picked], subfolder: Option<&str>) -> Option<bool> {
    let mut compared = false;
    for p in picked {
        let rel = subfolder
            .and_then(|s| p.entry.path.strip_prefix(s))
            .unwrap_or(&p.entry.path);
        let restored = dir.join(rel.trim_start_matches('/'));
        let same = match &p.original {
            Some(original) => {
                let Ok(want) = sha256(original) else {
                    continue;
                };
                // Changed since it was picked: its hash says nothing about the drive.
                if !unchanged(original, &p.entry) {
                    continue;
                }
                sha256(&restored).is_ok_and(|got| got == want)
            }
            None => std::fs::metadata(&restored).is_ok_and(|m| Some(m.len()) == p.entry.size),
        };
        if !same {
            return Some(false);
        }
        compared = true;
    }
    compared.then_some(true)
}

fn sha256(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut hasher = Sha256::new();
    std::io::copy(&mut std::fs::File::open(path)?, &mut hasher)?;
    Ok(hasher.finalize().to_vec())
}

/// A path inside a backup (`/C/Users/x` on Windows, `/home/x` elsewhere) as a path on this
/// computer.
fn local_path(tree: &str) -> PathBuf {
    let b = tree.as_bytes();
    if cfg!(windows)
        && b.len() >= 2
        && b[0] == b'/'
        && b[1].is_ascii_alphabetic()
        && (b.len() == 2 || b[2] == b'/')
    {
        return PathBuf::from(format!("{}:{}", &tree[1..2], tree[2..].replace('/', "\\")));
    }
    PathBuf::from(tree)
}

/// RFC 3339 time as restic records it (`2026-12-08T10:00:00.123456789+01:00`) to epoch seconds
/// and nanoseconds.
pub(crate) fn parse_time(s: &str) -> Option<(i64, u32)> {
    let (date, rest) = s.split_once('T')?;
    let mut ymd = date.splitn(3, '-').map(|p| p.parse::<i64>().ok());
    let (y, m, d) = (ymd.next()??, ymd.next()??, ymd.next()??);
    let zone_at = rest.find(['Z', 'z', '+', '-'])?;
    let (clock, zone) = rest.split_at(zone_at);
    let (hms, fraction) = clock.split_once('.').unwrap_or((clock, ""));
    let mut parts = hms.splitn(3, ':').map(|p| p.parse::<i64>().ok());
    let (h, min, sec) = (parts.next()??, parts.next()??, parts.next()??);
    if !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let nanos = format!("{:0<9}", &fraction[..fraction.len().min(9)])
        .parse::<u32>()
        .ok()?;
    let offset = match zone {
        "Z" | "z" => 0,
        _ => {
            let (zh, zm) = zone[1..].split_once(':')?;
            let minutes = zh.parse::<i64>().ok()? * 60 + zm.parse::<i64>().ok()?;
            if zone.starts_with('-') {
                -minutes * 60
            } else {
                minutes * 60
            }
        }
    };
    // Days since 1970-01-01 (proleptic Gregorian; Howard Hinnant's days_from_civil).
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some((days * 86_400 + h * 3_600 + min * 60 + sec - offset, nanos))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    fn file(path: &str, size: u64) -> BrowseEntry {
        BrowseEntry {
            name: path.rsplit('/').next().unwrap().to_string(),
            path: path.to_string(),
            entry_type: "file".to_string(),
            size: Some(size),
            mtime: None,
        }
    }

    /// The time the originals in these tests were backed up with.
    const BACKED_UP: &str = "2026-12-08T10:00:00+01:00";

    fn set_mtime(path: &Path, epoch: u64) {
        let file = std::fs::File::options().write(true).open(path).unwrap();
        file.set_modified(UNIX_EPOCH + std::time::Duration::from_secs(epoch))
            .unwrap();
    }

    fn scratch() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("aegis-rt-unit-{}", OsRng.gen::<u64>()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    /// Restores `content` as the copy of an original holding "hello" (Err: the restore fails
    /// with that message); `edit`: the original changes while the check runs. Returns the
    /// outcome and whether the check's folder is still there afterwards.
    async fn check_with(
        content: Result<&'static [u8], &'static str>,
        edit: bool,
    ) -> (anyhow::Result<Option<bool>>, bool) {
        let work = scratch();
        std::fs::create_dir_all(work.join("Docs")).unwrap();
        let original = work.join("Docs").join("a.txt");
        std::fs::write(&original, b"hello").unwrap();
        set_mtime(&original, 1_796_720_400);
        let mut entry = file("/home/u/Docs/a.txt", 5);
        entry.mtime = Some(BACKED_UP.to_string());
        let picked = vec![Picked {
            entry,
            original: Some(original.clone()),
        }];
        let used = Arc::new(Mutex::new(None));
        let seen = used.clone();
        let outcome = restore_and_compare(picked, Some("/home/u".into()), |dir| async move {
            *seen.lock().unwrap() = Some(dir.clone());
            if edit {
                std::fs::write(&original, b"hellO").unwrap();
            }
            let content = content.map_err(|e| anyhow::anyhow!("restic failed: {e}"))?;
            std::fs::create_dir_all(dir.join("Docs"))?;
            std::fs::write(dir.join("Docs").join("a.txt"), content)?;
            Ok(())
        })
        .await;
        let dir = used.lock().unwrap().clone().unwrap();
        assert!(dir.starts_with(std::env::temp_dir()));
        std::fs::remove_dir_all(&work).unwrap();
        (outcome, dir.exists())
    }

    #[tokio::test]
    async fn mismatch_is_a_problem_and_the_folder_is_always_removed() {
        let (outcome, left) = check_with(Ok(b"hellO"), false).await;
        assert_eq!(outcome.unwrap(), Some(false));
        assert!(!left);
        let (outcome, left) = check_with(Ok(b"hello"), false).await;
        assert_eq!(outcome.unwrap(), Some(true));
        assert!(!left);
        let (outcome, left) = check_with(Err("the drive could not be read"), false).await;
        let err = outcome.unwrap_err();
        assert!(err.downcast_ref::<LocalProblem>().is_none());
        assert!(!left);
    }

    #[tokio::test]
    async fn an_original_changed_during_the_check_is_skipped_not_failed() {
        let (outcome, left) = check_with(Ok(b"hello"), true).await;
        assert_eq!(outcome.unwrap(), None);
        assert!(!left);
    }

    #[tokio::test]
    async fn a_full_disk_here_is_this_computers_problem() {
        let (outcome, left) = check_with(Err("write a.txt: no space left on device"), false).await;
        assert!(outcome
            .unwrap_err()
            .downcast_ref::<LocalProblem>()
            .is_some());
        assert!(!left);
    }

    #[test]
    fn a_stopped_check_leaves_a_newer_checks_mark() {
        let mut tests = HashMap::new();
        let old = CancellationToken::new();
        tests.insert("b1".to_string(), old.clone());
        // Unplugged: the mark is removed and its check told to stop; then a new check starts.
        tests.remove("b1").unwrap().cancel();
        let new = CancellationToken::new();
        tests.insert("b1".to_string(), new.clone());
        release(&mut tests, "b1", &old);
        assert!(tests.contains_key("b1"));
        release(&mut tests, "b1", &new);
        assert!(!tests.contains_key("b1"));
    }

    #[cfg(unix)]
    #[test]
    fn check_folder_is_owner_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = scratch();
        let check = dir.join("check");
        private_dir(&check).unwrap();
        let mode = std::fs::metadata(&check).unwrap().permissions().mode() & 0o777;
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(mode, 0o700);
    }

    #[test]
    fn sweep_removes_only_check_folders() {
        let dir = scratch();
        let ours = dir.join(format!("{DIR_PREFIX}0123"));
        std::fs::create_dir_all(ours.join("Docs")).unwrap();
        std::fs::write(ours.join("Docs").join("a.txt"), b"x").unwrap();
        let file_like_ours = dir.join(format!("{DIR_PREFIX}file"));
        std::fs::write(&file_like_ours, b"x").unwrap();
        let other = dir.join("aegis-other");
        std::fs::create_dir(&other).unwrap();
        sweep_leftovers(&dir);
        let left = (ours.exists(), file_like_ours.exists(), other.exists());
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(left, (false, true, true));
    }

    #[test]
    fn picks_three_from_different_folders_and_never_changed_originals() {
        let files = vec![
            file("/nowhere-aegis/A/1", 10),
            file("/nowhere-aegis/A/2", 10),
            file("/nowhere-aegis/A/3", 10),
            file("/nowhere-aegis/B/1", 10),
            file("/nowhere-aegis/C/1", 10),
        ];
        // Made on another computer: compared by size, one per folder.
        let picked = pick(files.clone(), false);
        assert_eq!(picked.len(), 3);
        let mut folders: Vec<_> = picked
            .iter()
            .map(|p| p.entry.path.rsplit_once('/').unwrap().0.to_string())
            .collect();
        folders.dedup();
        folders.sort();
        folders.dedup();
        assert_eq!(folders.len(), 3);
        // Made here, but no original is left unchanged: nothing to compare, no false problem.
        assert!(pick(files, true).is_empty());
    }

    #[test]
    fn parses_restic_times() {
        assert_eq!(
            parse_time("2026-12-08T10:00:00+01:00"),
            Some((1_796_720_400, 0))
        );
        assert_eq!(parse_time("1970-01-01T00:00:01.5Z"), Some((1, 500_000_000)));
        assert_eq!(
            parse_time("2026-12-08T08:30:00.000000123-00:30"),
            Some((1_796_720_400, 123))
        );
        assert_eq!(parse_time("yesterday"), None);
    }
}

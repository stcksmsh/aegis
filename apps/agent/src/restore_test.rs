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

/// Runs the check on backup `drive_id`, whose entry in `restore_tests` the caller added; records
/// the result on the backup and removes the entry. `snapshot`: the version to check (None: the
/// newest one of this computer, else the newest). Ok(None): nothing was compared (no files, all
/// changed since, or the drive was unplugged or the check stopped).
pub async fn run(
    state: SharedState,
    drive_id: String,
    mount: PathBuf,
    passphrase: String,
    snapshot: Option<String>,
) -> anyhow::Result<Option<RestoreTest>> {
    let cancel = state
        .read()
        .await
        .restore_tests
        .get(&drive_id)
        .cloned()
        .unwrap_or_default();
    let outcome = check_backup(&state, &drive_id, &mount, &passphrase, snapshot, &cancel).await;
    let mut guard = state.write().await;
    guard.restore_tests.remove(&drive_id);
    let ok = match outcome {
        Ok(Some(Ok(ok))) => Some(ok),
        Ok(Some(Err(err))) => {
            if err.to_string() == crate::restic::WRONG_PASSPHRASE {
                return Err(err);
            }
            warn!("restore check failed: {}", Redact::new(err));
            Some(false)
        }
        Ok(None) => None,
        Err(err) => return Err(err),
    };
    let Some(ok) = ok else {
        info!("restore check: nothing compared");
        return Ok(None);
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
    Ok(Some(result))
}

/// Err: the check couldn't start. Ok(None): nothing to report. Ok(Some(Err)): reading the backup
/// failed while the drive stayed plugged in.
async fn check_backup(
    state: &SharedState,
    drive_id: &str,
    mount: &Path,
    passphrase: &str,
    snapshot: Option<String>,
    cancel: &CancellationToken,
) -> anyhow::Result<Option<anyhow::Result<bool>>> {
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
        Ok(None) => None,
        Err(_) if unplugged => None,
        Ok(Some(ok)) => Some(Ok(ok)),
        Err(err) => Some(Err(err)),
    })
}

async fn check(
    restic: &Restic,
    repo: &Path,
    passphrase: &str,
    snapshot: Option<&str>,
    made_here: bool,
    cancel: &CancellationToken,
) -> anyhow::Result<Option<bool>> {
    let snapshots = restic.snapshots(repo, passphrase).await?;
    let found = match snapshot {
        Some(id) => snapshots.iter().find(|s| s.id.starts_with(id)),
        None => snapshots
            .iter()
            .rev()
            .find(|s| s.hostname.as_deref() == Some(restic.host.as_str()))
            .or(snapshots.last()),
    };
    let Some(snap) = found else {
        return Ok(None);
    };
    let files = restic.ls_files(repo, passphrase, &snap.id).await?;
    let picked = tokio::task::spawn_blocking(move || pick(files, made_here))
        .await
        .context("pick files")?;
    if picked.is_empty() {
        return Ok(None);
    }
    let subfolder = restore_subfolder(&snap.paths);
    let includes: Vec<String> = picked.iter().map(|p| p.entry.path.clone()).collect();
    restore_and_compare(picked, subfolder, |dir| async move {
        restic
            .restore_cancellable(repo, passphrase, &snap.id, &dir, &includes, cancel.clone())
            .await
    })
    .await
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

/// Restores into a new folder under the temp folder (via `restore`), compares, and removes the
/// folder whatever happened. Ok(None): no file could be compared.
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
    std::fs::create_dir(&dir).context("create restore check folder")?;
    let outcome = match restore(dir.clone()).await {
        Ok(()) => {
            let at = dir.clone();
            tokio::task::spawn_blocking(move || compare(&at, &picked, subfolder.as_deref()))
                .await
                .context("compare files")
        }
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

/// Compares each restored file with its original (or, without one, its recorded size). An
/// original that can't be read is left out. None: nothing was compared.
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
fn parse_time(s: &str) -> Option<(i64, u32)> {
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

    /// Restores `content` as the copy of an original holding "hello"; returns the outcome and
    /// whether the check's folder is still there afterwards.
    async fn check_with(content: Option<&'static [u8]>) -> (anyhow::Result<Option<bool>>, bool) {
        let work = std::env::temp_dir().join(format!("aegis-rt-unit-{}", OsRng.gen::<u64>()));
        std::fs::create_dir_all(work.join("Docs")).unwrap();
        let original = work.join("Docs").join("a.txt");
        std::fs::write(&original, b"hello").unwrap();
        let picked = vec![Picked {
            entry: file("/home/u/Docs/a.txt", 5),
            original: Some(original),
        }];
        let used = Arc::new(Mutex::new(None));
        let seen = used.clone();
        let outcome = restore_and_compare(picked, Some("/home/u".into()), |dir| async move {
            *seen.lock().unwrap() = Some(dir.clone());
            let Some(content) = content else {
                anyhow::bail!("the drive could not be read");
            };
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
        let (outcome, left) = check_with(Some(b"hellO")).await;
        assert_eq!(outcome.unwrap(), Some(false));
        assert!(!left);
        let (outcome, left) = check_with(Some(b"hello")).await;
        assert_eq!(outcome.unwrap(), Some(true));
        assert!(!left);
        let (outcome, left) = check_with(None).await;
        assert!(outcome.is_err());
        assert!(!left);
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

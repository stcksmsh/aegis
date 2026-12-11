//! Restore kit on the backup drive: `AEGIS-RESTORE/` with restore scripts for every OS,
//! README in English plus one in the app's language (when there is one), and the restic programs, so backups can be restored without Aegis.
//! Refreshed after each successful backup when outdated.

use anyhow::Context;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::fs;
use std::path::Path;

/// Bump when the scripts or README change, so drives get the new version.
pub const KIT_VERSION: u32 = 3;
pub const KIT_DIR: &str = "AEGIS-RESTORE";

/// (file name, content, Windows line endings)
const TEXT_FILES: &[(&str, &str, bool)] = &[
    ("README.txt", include_str!("../kit/README.txt"), true),
    (
        "restore-windows.bat",
        include_str!("../kit/restore-windows.bat"),
        false,
    ),
    (
        "restore-windows.ps1",
        include_str!("../kit/restore-windows.ps1"),
        true,
    ),
    (
        "restore-mac.command",
        include_str!("../kit/restore.sh"),
        false,
    ),
    ("restore-linux.sh", include_str!("../kit/restore.sh"), false),
];

/// Restore instructions in other languages, by the file name `kit_readme` gives for that
/// language. Written next to README.txt when Aegis runs in that language.
const LOCAL_READMES: &[(&str, &str)] = &[("PROCITAJ.txt", include_str!("../kit/PROCITAJ.txt"))];

#[derive(Debug, Serialize, Deserialize)]
struct KitInfo {
    kit_version: u32,
    #[serde(flatten)]
    extra: Map<String, Value>,
}

/// Writes or updates the kit on the drive at `root`. `assets` is the folder with the restic
/// archives + SHA256SUMS bundled with the app (None when running without them, e.g. dev builds).
/// Returns true if anything was written.
pub fn refresh(root: &Path, assets: Option<&Path>) -> anyhow::Result<bool> {
    refresh_with_readme(root, assets, &crate::i18n::t("kit_readme"))
}

/// `refresh`, with `readme` the file name of the README in the app's language.
fn refresh_with_readme(root: &Path, assets: Option<&Path>, readme: &str) -> anyhow::Result<bool> {
    let dir = root.join(KIT_DIR);
    let info_path = dir.join("kit.json");
    let installed = fs::read_to_string(&info_path)
        .ok()
        .and_then(|s| serde_json::from_str::<KitInfo>(&s).ok());
    if installed
        .as_ref()
        .is_some_and(|i| i.kit_version > KIT_VERSION)
    {
        return Ok(false); // written by a newer Aegis; never downgrade
    }
    let assets = assets.filter(|a| a.join("SHA256SUMS").is_file());
    let sums_differ = assets.is_some_and(|a| {
        fs::read(a.join("SHA256SUMS")).ok() != fs::read(dir.join("restic").join("SHA256SUMS")).ok()
    });
    let local = LOCAL_READMES.iter().find(|(name, _)| *name == readme);
    if installed
        .as_ref()
        .is_some_and(|i| i.kit_version == KIT_VERSION)
        && !sums_differ
        && local.is_none_or(|(name, _)| dir.join(name).is_file())
    {
        return Ok(false);
    }

    fs::create_dir_all(&dir).context("create kit dir")?;
    let local = local.map(|(name, content)| (*name, *content, true));
    for (name, content, crlf) in TEXT_FILES.iter().copied().chain(local) {
        let mut text = if crlf {
            content.replace('\n', "\r\n")
        } else {
            content.to_string()
        };
        // Old Windows Notepad reads a file without a BOM as ANSI and garbles č, ž, š.
        if local.is_some_and(|(n, ..)| n == name) && !text.starts_with('\u{feff}') {
            text.insert(0, '\u{feff}');
        }
        write_atomic(&dir.join(name), text.as_bytes())?;
        #[cfg(unix)]
        if name.ends_with(".sh") || name.ends_with(".command") {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(dir.join(name), fs::Permissions::from_mode(0o755));
        }
    }

    if let Some(assets) = assets.filter(|_| sums_differ) {
        let restic_dir = dir.join("restic");
        fs::create_dir_all(&restic_dir).context("create kit restic dir")?;
        // Drop programs from an older restic version.
        for entry in fs::read_dir(&restic_dir).context("list kit")?.flatten() {
            let _ = fs::remove_file(entry.path());
        }
        // SHA256SUMS last: its presence means the programs next to it are complete.
        let mut names: Vec<_> = fs::read_dir(assets)
            .context("list bundled kit")?
            .flatten()
            .map(|e| e.file_name())
            .filter(|n| n != "SHA256SUMS")
            .collect();
        names.push("SHA256SUMS".into());
        for name in names {
            let bytes = fs::read(assets.join(&name)).context("read bundled kit file")?;
            write_atomic(&restic_dir.join(&name), &bytes)?;
        }
    }

    let mut info = installed.unwrap_or(KitInfo {
        kit_version: KIT_VERSION,
        extra: Map::new(),
    });
    info.kit_version = KIT_VERSION;
    let json = serde_json::to_string_pretty(&info).context("serialize kit info")?;
    write_atomic(&info_path, json.as_bytes())?;
    Ok(true)
}

fn write_atomic(path: &Path, bytes: &[u8]) -> anyhow::Result<()> {
    let tmp = path.with_extension("part");
    fs::write(&tmp, bytes)
        .and_then(|_| fs::rename(&tmp, path))
        .inspect_err(|_| {
            let _ = fs::remove_file(&tmp);
        })
        .with_context(|| format!("write {}", path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_kit_once_and_refreshes_when_restic_changes() {
        let base = std::env::temp_dir().join(format!("aegis-kit-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let (root, assets) = (base.join("drive"), base.join("assets"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&assets).unwrap();
        fs::write(assets.join("restic_1_linux_amd64.bz2"), "old").unwrap();
        fs::write(assets.join("SHA256SUMS"), "v1").unwrap();

        assert!(refresh(&root, Some(&assets)).unwrap());
        let kit = root.join(KIT_DIR);
        assert!(kit.join("README.txt").is_file());
        assert!(
            !kit.join("PROCITAJ.txt").exists(),
            "Serbian file only when Aegis runs in Serbian"
        );
        assert!(kit.join("restore-mac.command").is_file());
        assert!(kit.join("restic/restic_1_linux_amd64.bz2").is_file());
        assert!(
            !refresh(&root, Some(&assets)).unwrap(),
            "up to date: no rewrite"
        );

        fs::remove_file(assets.join("restic_1_linux_amd64.bz2")).unwrap();
        fs::write(assets.join("restic_2_linux_amd64.bz2"), "new").unwrap();
        fs::write(assets.join("SHA256SUMS"), "v2").unwrap();
        assert!(refresh(&root, Some(&assets)).unwrap());
        assert!(!kit.join("restic/restic_1_linux_amd64.bz2").exists());
        assert!(kit.join("restic/restic_2_linux_amd64.bz2").is_file());

        // A kit from a newer Aegis is left alone.
        fs::write(kit.join("kit.json"), r#"{"kit_version": 99}"#).unwrap();
        assert!(!refresh(&root, None).unwrap());
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn readmes_end_with_made_with_line_and_reach_old_kits() {
        let (_, readme, _) = TEXT_FILES[0];
        assert!(readme.ends_with("\nMade with Aegis - free at kostavukicevic.com/aegis\n"));
        // Old Windows Notepad shows anything else in a file without a BOM as garbage.
        assert!(readme.is_ascii());
        let (_, procitaj) = LOCAL_READMES[0];
        assert!(
            procitaj.ends_with("\nNapravljeno uz Aegis - besplatno na kostavukicevic.com/aegis\n")
        );

        // Drives carrying the kit before the line was added get the new READMEs.
        let base = std::env::temp_dir().join(format!("aegis-kit-v1-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let kit = base.join(KIT_DIR);
        fs::create_dir_all(&kit).unwrap();
        fs::write(kit.join("kit.json"), r#"{"kit_version": 1}"#).unwrap();
        assert!(refresh(&base, None).unwrap());
        let written = fs::read_to_string(kit.join("README.txt")).unwrap();
        assert!(written.ends_with("Made with Aegis - free at kostavukicevic.com/aegis\r\n"));
        let _ = fs::remove_dir_all(&base);
    }

    #[test]
    fn serbian_readme_has_one_bom_and_reaches_version_2_kits() {
        let base = std::env::temp_dir().join(format!("aegis-kit-bom-{}", std::process::id()));
        let _ = fs::remove_dir_all(&base);
        let kit = base.join(KIT_DIR);
        fs::create_dir_all(&kit).unwrap();
        // A drive with today's kit: Serbian README without the BOM.
        fs::write(kit.join("kit.json"), r#"{"kit_version": 2}"#).unwrap();
        fs::write(kit.join("PROCITAJ.txt"), "stari tekst").unwrap();
        assert!(refresh_with_readme(&base, None, "PROCITAJ.txt").unwrap());

        let (_, procitaj) = LOCAL_READMES[0];
        let written = fs::read(kit.join("PROCITAJ.txt")).unwrap();
        let text = written
            .strip_prefix(b"\xEF\xBB\xBF")
            .expect("starts with a BOM");
        assert!(!text.starts_with(b"\xEF\xBB\xBF"), "BOM written twice");
        assert_eq!(text, procitaj.replace('\n', "\r\n").as_bytes());
        // English README stays plain ASCII for old Notepad.
        assert!(fs::read(kit.join("README.txt")).unwrap().is_ascii());
        assert!(!refresh_with_readme(&base, None, "PROCITAJ.txt").unwrap());
        let _ = fs::remove_dir_all(&base);
    }
}

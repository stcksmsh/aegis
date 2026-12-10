//! Where Restore puts files by default: a new folder on the Desktop ("Restored 6 Dec 2026"),
//! never one that was already there.

use std::path::{Path, PathBuf};

/// The Desktop, or the home folder on a computer without one.
pub(crate) fn desktop_dir() -> Option<PathBuf> {
    let dirs = directories::UserDirs::new()?;
    Some(
        dirs.desktop_dir()
            .filter(|d| d.is_dir())
            .unwrap_or(dirs.home_dir())
            .to_path_buf(),
    )
}

/// The name the UI asked for as one folder name every OS accepts: no separators or characters
/// Windows refuses, no leading or trailing dots and spaces. None if nothing is left.
pub(crate) fn folder_name(name: &str) -> Option<String> {
    let name: String = name
        .chars()
        .map(|c| {
            if c.is_control() || r#"/\:*?"<>|"#.contains(c) {
                '-'
            } else {
                c
            }
        })
        .take(100)
        .collect();
    let name = name.trim_matches(|c: char| c == '.' || c.is_whitespace());
    if name.is_empty() {
        return None;
    }
    // Windows refuses device names as the part before the first dot ("CON", "nul.txt", "COM1 .x").
    let stem_len = name.find('.').unwrap_or(name.len());
    let stem = name[..stem_len].trim_end().to_ascii_uppercase();
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ((stem.starts_with("COM") || stem.starts_with("LPT"))
            && stem.len() == 4
            && matches!(stem.as_bytes()[3], b'1'..=b'9'));
    Some(match reserved {
        true => format!("{}_{}", &name[..stem_len], &name[stem_len..]),
        false => name.to_string(),
    })
}

/// Makes a new, empty folder `name` in `parent`, or "name (2)", "name (3)", … when that is
/// taken, so a restore into a new folder never lands in one that was already there.
pub(crate) fn make_new(parent: &Path, name: &str) -> std::io::Result<PathBuf> {
    for n in 1..1000 {
        let path = match n {
            1 => parent.join(name),
            _ => parent.join(format!("{name} ({n})")),
        };
        match std::fs::create_dir(&path) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            made => return made.map(|()| path),
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn taken_name_gets_a_number() {
        let parent =
            std::env::temp_dir().join(format!("aegis-restore-folder-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&parent);
        std::fs::create_dir_all(parent.join("Restored 6 Dec 2026")).unwrap();
        std::fs::write(parent.join("Restored 6 Dec 2026").join("mine.txt"), "mine").unwrap();
        let second = make_new(&parent, "Restored 6 Dec 2026");
        let third = make_new(&parent, "Restored 6 Dec 2026");
        let _ = std::fs::remove_dir_all(&parent);
        assert_eq!(second.unwrap(), parent.join("Restored 6 Dec 2026 (2)"));
        assert_eq!(third.unwrap(), parent.join("Restored 6 Dec 2026 (3)"));
    }

    #[test]
    fn folder_name_is_one_safe_name() {
        assert_eq!(
            folder_name("Restored 6 Dec 2026").as_deref(),
            Some("Restored 6 Dec 2026")
        );
        assert_eq!(
            folder_name("Restored 12/6/2026").as_deref(),
            Some("Restored 12-6-2026")
        );
        assert_eq!(
            folder_name("Vraćeno 6. 12. 2026.").as_deref(),
            Some("Vraćeno 6. 12. 2026")
        );
        assert_eq!(folder_name("../..").as_deref(), Some("-"));
        assert_eq!(folder_name(".."), None);
        assert_eq!(folder_name("   "), None);
        assert_eq!(folder_name("CON").as_deref(), Some("CON_"));
        assert_eq!(folder_name("nul.txt").as_deref(), Some("nul_.txt"));
        assert_eq!(folder_name("Com7 .x").as_deref(), Some("Com7 _.x"));
        assert_eq!(folder_name("lpt9").as_deref(), Some("lpt9_"));
        assert_eq!(folder_name("COM0").as_deref(), Some("COM0"));
        assert_eq!(folder_name("Console").as_deref(), Some("Console"));
    }
}

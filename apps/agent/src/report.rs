//! Report a problem: a short report for a bug report, the full log saved to a file, and the
//! GitHub or email page that sends it. Everything is scrubbed of names, paths and ids first:
//! nothing that says who the user is or what their files are called leaves the agent.

use crate::state::{AgentRuntimeState, RunStatus, SharedState};
use axum::extract::State;
use axum::http::{header, StatusCode};
use axum::Json;
use serde::Deserialize;
use std::path::{Path, PathBuf};

/// Log lines in the short report.
const REPORT_LINES: usize = 100;
/// A longer log line is cut here, so one huge line can't fill the report.
const MAX_LINE: usize = 400;
/// Where the log part of the report starts; lines after it are trimmed first to fit a link.
const LOG_MARKER: &str = "Log (newest last):";
const NO_LOG: &str = "No log file yet.";
const ATTACH_HINT: &str = "Please attach the full log file if you can (Save full log…).";
const GITHUB_NEW: &str = "https://github.com/stcksmsh/aegis/issues/new?";
const MAILTO: &str = "mailto:support.aegis@kostavukicevic.com?";
/// Settings > About > Support Aegis.
const SPONSORS_URL: &str = "https://github.com/sponsors/stcksmsh";
const GITHUB_LIMIT: usize = 6000;
const MAIL_LIMIT: usize = 1800;

/// Replaces what identifies the user in a log line.
pub struct Scrubber {
    /// Backed-up folders and the drive: anything below them becomes `<file>`.
    roots: Vec<String>,
    home: Option<String>,
    /// Whole words and what replaces them: user names, labels.
    words: Vec<(String, &'static str)>,
}

impl Scrubber {
    pub fn new(
        home: Option<&Path>,
        roots: &[PathBuf],
        users: &[String],
        backups: &[String],
        drives: &[String],
    ) -> Self {
        let mut all_roots: Vec<String> = roots
            .iter()
            .flat_map(|r| path_spellings(&r.to_string_lossy()))
            .filter(|r| r.len() > 1)
            .collect();
        // Longest first: a folder inside another is matched as itself.
        all_roots.sort_by_key(|r| std::cmp::Reverse(r.len()));
        let mut words = Vec::new();
        for (list, with) in [
            (users, "<user>"),
            (backups, "<backup>"),
            (drives, "<drive>"),
        ] {
            for w in list {
                let w = w.trim();
                if !w.is_empty() {
                    words.push((w.to_string(), with));
                }
            }
        }
        words.sort_by_key(|(w, _)| std::cmp::Reverse(w.len()));
        Scrubber {
            roots: all_roots,
            home: home
                .map(|h| h.to_string_lossy().into_owned())
                .filter(|h| h.len() > 1),
            words,
        }
    }

    /// From what the agent knows now: the home folder, user and computer name, the backups'
    /// folders and names, and the plugged-in drive.
    pub fn from_state(state: &AgentRuntimeState) -> Self {
        let dirs = directories::BaseDirs::new();
        let home = dirs.as_ref().map(|d| d.home_dir().to_path_buf());
        let config = &state.config;
        let mut roots: Vec<PathBuf> = config
            .backup_sources
            .iter()
            .chain(
                config
                    .trusted_drives
                    .values()
                    .chain(config.restore_drives.values())
                    .flat_map(|d| d.backup_sources.iter().flatten()),
            )
            .map(|s| crate::backup::expand_home(&s.path))
            .collect();
        let mut drives: Vec<String> = state.drive_status.label.iter().cloned().collect();
        if let Some(mount) = &state.drive_status.mount_path {
            roots.push(PathBuf::from(mount));
            // A drive is usually mounted under its own name.
            drives.extend(
                Path::new(mount)
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned()),
            );
        }
        let mut users: Vec<String> = ["USER", "USERNAME", "LOGNAME"]
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .collect();
        users.extend(
            home.as_ref()
                .and_then(|h| h.file_name())
                .map(|n| n.to_string_lossy().into_owned()),
        );
        users.extend(sysinfo::System::host_name());
        let mut backups: Vec<String> = config
            .trusted_drives
            .values()
            .chain(config.restore_drives.values())
            .filter_map(|d| d.label.clone())
            .collect();
        backups.extend(config.backup_sources.iter().map(|s| s.label.clone()));
        Scrubber::new(home.as_deref(), &roots, &users, &backups, &drives)
    }

    pub fn line(&self, line: &str) -> String {
        // Cut last: a cut through a path or name would stop it being recognised.
        let mut s = line.to_string();
        for root in &self.roots {
            s = hide_below(&s, root);
        }
        if let Some(home) = &self.home {
            for spelling in path_spellings(home) {
                s = s.replace(&spelling, "<home>");
            }
        }
        s = hide_emails(&s);
        for (word, with) in &self.words {
            s = replace_word(&s, word, with);
        }
        cut(&shorten_ids(&s))
    }
}

/// A path as it shows in a log: as is, and with Windows backslashes doubled by `{:?}`.
fn path_spellings(path: &str) -> Vec<String> {
    let mut out = vec![path.to_string()];
    if path.contains('\\') {
        out.push(path.replace('\\', "\\\\"));
    }
    out
}

fn cut(line: &str) -> String {
    match line.char_indices().nth(MAX_LINE) {
        Some((i, _)) => format!("{}…", &line[..i]),
        None => line.to_string(),
    }
}

/// `root/any/thing` becomes `root/<file>`. The path ends at its closing quote when quoted;
/// otherwise at ": " (an error after it) or at the next ` name=` field, so a file name with
/// spaces is hidden whole.
fn hide_below(s: &str, root: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(root) {
        let after = &rest[i + root.len()..];
        let sep = after
            .chars()
            .next()
            .filter(|c| *c == '/' || *c == '\\')
            .map(|_| if after.starts_with("\\\\") { 2 } else { 1 });
        let Some(sep) = sep else {
            out.push_str(&rest[..i + root.len()]);
            rest = after;
            continue;
        };
        let quote = rest[..i].chars().last().filter(|c| matches!(c, '"' | '\''));
        let below = &after[sep..];
        let end = match quote {
            Some(q) => below.find(q).unwrap_or(below.len()),
            None => unquoted_path_end(below),
        };
        out.push_str(&rest[..i + root.len() + sep]);
        if end > 0 {
            out.push_str("<file>");
        }
        rest = &below[end..];
    }
    out.push_str(rest);
    out
}

fn unquoted_path_end(s: &str) -> usize {
    let mut end = s.find(": ").unwrap_or(s.len());
    for (i, _) in s.match_indices(' ') {
        let word = &s[i + 1..];
        let name = word
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
            .unwrap_or(word.len());
        if name > 0 && word[name..].starts_with('=') {
            end = end.min(i);
            break;
        }
    }
    end
}

/// Replaces `word` where no letter or digit touches it, and not inside a `<placeholder>`.
fn replace_word(s: &str, word: &str, with: &str) -> String {
    let mut out = String::new();
    let mut rest = s;
    while let Some(i) = rest.find(word) {
        let before = out
            .chars()
            .last()
            .filter(|_| i == 0)
            .or_else(|| rest[..i].chars().last());
        let after = rest[i + word.len()..].chars().next();
        let joined = |c: Option<char>, mark| c.is_some_and(|c| c.is_alphanumeric() || c == mark);
        out.push_str(&rest[..i]);
        if joined(before, '<') || joined(after, '>') {
            out.push_str(word);
        } else {
            out.push_str(with);
        }
        rest = &rest[i + word.len()..];
    }
    out.push_str(rest);
    out
}

fn hide_emails(s: &str) -> String {
    let local = |c: char| c.is_ascii_alphanumeric() || "._%+-".contains(c);
    let domain = |c: char| c.is_ascii_alphanumeric() || ".-".contains(c);
    let mut out = String::new();
    let mut rest = s;
    while let Some(at) = rest.find('@') {
        let start = rest[..at].rfind(|c: char| !local(c)).map_or(0, |i| {
            i + rest[i..].chars().next().map_or(1, char::len_utf8)
        });
        let end = rest[at + 1..]
            .find(|c: char| !domain(c))
            .map_or(rest.len(), |i| at + 1 + i);
        if start < at && rest[at + 1..end].trim_end_matches('.').contains('.') {
            out.push_str(&rest[..start]);
            out.push_str("<email>");
        } else {
            out.push_str(&rest[..end]);
        }
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

/// Drive, backup and version ids (long hex) keep their first 8 characters: enough to tell them
/// apart in a report, not enough to find them.
fn shorten_ids(s: &str) -> String {
    let mut out = String::new();
    let mut run = String::new();
    let flush = |out: &mut String, run: &mut String| {
        if run.len() >= 16 && run.chars().all(|c| c.is_ascii_hexdigit()) {
            out.push_str(&run[..8]);
        } else {
            out.push_str(run);
        }
        run.clear();
    };
    for c in s.chars() {
        if c.is_ascii_alphanumeric() {
            run.push(c);
        } else {
            flush(&mut out, &mut run);
            out.push(c);
        }
    }
    flush(&mut out, &mut run);
    out
}

/// The newest log files, oldest first: today's and yesterday's (none older than two days).
fn recent_logs(dir: &Path) -> Vec<PathBuf> {
    let two_days = std::time::Duration::from_secs(2 * 86400);
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().starts_with("agent.log"))
        .filter(|e| {
            e.metadata()
                .and_then(|m| m.modified())
                .ok()
                .and_then(|t| t.elapsed().ok())
                .is_some_and(|age| age < two_days)
        })
        .map(|e| e.path())
        .collect();
    files.sort();
    files.split_off(files.len().saturating_sub(2))
}

/// All lines of today's and yesterday's log, oldest first.
fn log_lines(dir: Option<&Path>) -> Vec<String> {
    dir.map(recent_logs)
        .unwrap_or_default()
        .iter()
        .filter_map(|f| std::fs::read(f).ok())
        .flat_map(|bytes| {
            String::from_utf8_lossy(&bytes)
                .lines()
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Version, system, drive and each backup's last result, then the log lines given.
fn render(state: &AgentRuntimeState, lines: &[String], scrub: &Scrubber) -> String {
    let os = sysinfo::System::long_os_version().unwrap_or_else(|| std::env::consts::OS.into());
    let drive = state
        .drive_status
        .mount_path
        .as_deref()
        .filter(|_| state.drive_status.connected)
        .and_then(filesystem_of)
        .unwrap_or_else(|| "none plugged in".into());
    let config = &state.config;
    let mut ids: Vec<&String> = config.trusted_drives.keys().collect();
    ids.sort();
    let results: Vec<String> = ids
        .iter()
        .map(|id| {
            let result = match state.last_runs.get(*id) {
                None => "not run yet",
                Some(r) if r.status == RunStatus::Failed => r.code.as_deref().unwrap_or("unknown"),
                Some(_) => "ok",
            };
            format!("{}: {result}", id.chars().take(8).collect::<String>())
        })
        .collect();
    let mut out = format!(
        "Aegis {}\nSystem: {os}\nDrive: {drive}\nBackups: {}\nLast results: {}\n\n{LOG_MARKER}\n",
        env!("CARGO_PKG_VERSION"),
        config.trusted_drives.len(),
        if results.is_empty() {
            "none".into()
        } else {
            results.join(", ")
        },
    );
    if lines.is_empty() {
        out.push_str(NO_LOG);
        out.push('\n');
    }
    for l in lines {
        out.push_str(&scrub.line(l));
        out.push('\n');
    }
    out
}

fn filesystem_of(mount: &str) -> Option<String> {
    let disks = sysinfo::Disks::new_with_refreshed_list();
    disks
        .list()
        .iter()
        .find(|d| d.mount_point() == Path::new(mount))
        .map(|d| d.file_system().to_string_lossy().into_owned())
        .filter(|fs| !fs.is_empty())
}

/// GET /v1/report: the short report, as plain text.
pub async fn get_report(State(state): State<SharedState>) -> impl axum::response::IntoResponse {
    let lines = log_lines(crate::logging::log_dir().as_deref());
    let guard = state.read().await;
    let tail = &lines[lines.len().saturating_sub(REPORT_LINES)..];
    let text = render(&guard, tail, &Scrubber::from_state(&guard));
    ([(header::CONTENT_TYPE, "text/plain; charset=utf-8")], text)
}

#[derive(Deserialize)]
pub struct SaveRequest {
    path: String,
}

/// POST /v1/report/save: the whole scrubbed log of today and yesterday, to a .txt file the
/// user picked in the save dialog (which asked before replacing a file).
pub async fn save_report(
    State(state): State<SharedState>,
    Json(req): Json<SaveRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    let path = PathBuf::from(&req.path);
    if !is_txt(&path) {
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("report_save_txt_only"),
        ));
    }
    let lines = log_lines(crate::logging::log_dir().as_deref());
    let text = {
        let guard = state.read().await;
        render(&guard, &lines, &Scrubber::from_state(&guard))
    };
    std::fs::write(&path, text).map_err(|err| {
        tracing::warn!("Saving the log for a report failed: {err}");
        (
            StatusCode::INTERNAL_SERVER_ERROR,
            crate::i18n::t("couldn_t_save_file").replace(
                "{{file}}",
                &path.file_name().unwrap_or_default().to_string_lossy(),
            ),
        )
    })?;
    Ok(StatusCode::NO_CONTENT)
}

fn is_txt(path: &Path) -> bool {
    path.is_absolute()
        && path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("txt"))
        && path.file_stem().is_some_and(|s| !s.is_empty())
        && path.parent().is_some_and(Path::is_dir)
}

#[derive(Deserialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum SendTo {
    Github,
    Email,
}

#[derive(Deserialize)]
pub struct OpenRequest {
    to: SendTo,
    /// The report as the user left it in the dialog.
    text: String,
}

/// POST /v1/report/open: opens a new GitHub issue or an email with the user's text. Only when
/// the user clicked; the text is what they saw and edited.
pub async fn open_report(Json(req): Json<OpenRequest>) -> Result<StatusCode, (StatusCode, String)> {
    let url = report_url(req.to, &req.text).ok_or_else(|| {
        (
            StatusCode::BAD_REQUEST,
            crate::i18n::t("report_too_long_for_link"),
        )
    })?;
    if !allowed_url(&url) {
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("couldn_t_open_the_web_page"),
        ));
    }
    crate::ipc::open_page(&url)
}

/// POST /v1/support-page: opens the page where people can support Aegis. Nothing from the
/// request reaches the address.
pub async fn open_support_page(
    Json(crate::ipc::SourceCodeRequest {}): Json<crate::ipc::SourceCodeRequest>,
) -> Result<StatusCode, (StatusCode, String)> {
    if !allowed_url(SPONSORS_URL) {
        return Err((
            StatusCode::BAD_REQUEST,
            crate::i18n::t("couldn_t_open_the_web_page"),
        ));
    }
    crate::ipc::open_page(SPONSORS_URL)
}

/// The address with the text in it, under the length a browser or mail app takes. Log lines
/// go first, oldest first; the user's own words never. None: too long even without them.
fn report_url(to: SendTo, text: &str) -> Option<String> {
    let (limit, title) = match to {
        SendTo::Github => (GITHUB_LIMIT, "title"),
        SendTo::Email => (MAIL_LIMIT, "subject"),
    };
    let subject = format!("Problem report (Aegis {})", env!("CARGO_PKG_VERSION"));
    let (head, log) = match text.find(LOG_MARKER) {
        Some(i) => {
            let split = text[i..].find('\n').map_or(text.len(), |n| i + n + 1);
            (&text[..split], &text[split..])
        }
        None => (text, ""),
    };
    let mut log: Vec<&str> = log.lines().collect();
    loop {
        let mut body = head.to_string();
        if !body.ends_with('\n') && !log.is_empty() {
            body.push('\n');
        }
        body.push_str(&log.join("\n"));
        body = format!("{}\n\n{ATTACH_HINT}", body.trim_end());
        let url = match to {
            SendTo::Github => format!(
                "{GITHUB_NEW}template=bug_report.yml&labels=bug&{title}={}&body={}",
                encode(&subject),
                encode(&body)
            ),
            SendTo::Email => format!(
                "{MAILTO}{title}={}&body={}",
                encode(&subject),
                encode(&body)
            ),
        };
        if url.len() <= limit {
            return Some(url);
        }
        if log.is_empty() {
            return None;
        }
        log.remove(0);
    }
}

fn encode(s: &str) -> String {
    let mut out = String::new();
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-._~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// Only a new issue on Aegis's own GitHub or an email to its support address, written the way
/// `report_url` writes them: the query is plain `name=value` pairs, percent-encoded. Or the
/// support page, exactly.
fn allowed_url(url: &str) -> bool {
    if url == SPONSORS_URL {
        return true;
    }
    let Some(query) = url
        .strip_prefix(GITHUB_NEW)
        .or_else(|| url.strip_prefix(MAILTO))
    else {
        return false;
    };
    !query.is_empty()
        && query.split('&').all(|pair| {
            pair.split_once('=').is_some_and(|(name, value)| {
                !name.is_empty()
                    && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
                    && valid_encoded(value)
            })
        })
}

fn valid_encoded(value: &str) -> bool {
    let b = value.as_bytes();
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if b.len() > i + 2
                && b[i + 1].is_ascii_hexdigit()
                && b[i + 2].is_ascii_hexdigit() =>
            {
                i += 3
            }
            c if c.is_ascii_alphanumeric() || b"-._~".contains(&c) => i += 1,
            _ => return false,
        }
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scrubber() -> Scrubber {
        Scrubber::new(
            Some(Path::new("/home/ana")),
            &[
                PathBuf::from("/home/ana/Tax Papers"),
                PathBuf::from("/media/ana/ANA STICK"),
            ],
            &["ana".into(), "ana-laptop".into()],
            &["Family laptop".into()],
            &["ANA STICK".into()],
        )
    }

    #[test]
    fn scrubbing_leaves_nothing_personal() {
        let s = scrubber();
        let log = [
            "INFO backing up path=/home/ana/Tax Papers/2025 return.pdf size=3",
            "WARN open \"/home/ana/Tax Papers/secret plan.txt\": permission denied",
            "ERROR /home/ana/Tax Papers/divorce notes.odt: no such file",
            "INFO drive ANA STICK mounted at /media/ana/ANA STICK/.aegis/repo",
            "INFO backup Family laptop for ana on ana-laptop, mail ana.k+x@example.org",
            "INFO config at /home/ana/.config/aegis/config.json",
        ]
        .map(|l| s.line(l))
        .join("\n");
        for leak in [
            "/home/ana",
            "Tax Papers/2025",
            "2025 return",
            "secret plan",
            "divorce",
            "ANA STICK",
            "Family laptop",
            "ana-laptop",
            "example.org",
            " ana ",
            ".aegis/repo",
        ] {
            assert!(!log.contains(leak), "{leak:?} left in:\n{log}");
        }
        assert!(log.contains("<home>/Tax Papers/<file> size=3"), "{log}");
        assert!(
            log.contains("\"<home>/Tax Papers/<file>\": permission denied"),
            "{log}"
        );
        assert!(log.contains("<home>/.config/aegis/config.json"), "{log}");
        assert!(log.contains("<email>"), "{log}");
    }

    #[test]
    fn windows_paths_and_ids() {
        let s = Scrubber::new(
            Some(Path::new(r"C:\Users\ana")),
            &[PathBuf::from(r"C:\Users\ana\Documents")],
            &["ana".into()],
            &[],
            &[],
        );
        let id = "3f9a1c0be47d22aa9e01c3b5d7f6a8e0c1b2d3e4f5a6b7c8d9e0f1a2b3c4d5e6";
        let line = s.line(&format!(
            r#"Failed "C:\\Users\\ana\\Documents\\bank.xlsx" drive={id} snapshot 1a2b3c4d5e6f7a8b9c"#
        ));
        assert_eq!(
            line,
            r#"Failed "<home>\\Documents\\<file>" drive=3f9a1c0b snapshot 1a2b3c4d"#
        );
        // A word that merely contains the user name stays.
        assert_eq!(s.line("banana"), "banana");
    }

    #[test]
    fn huge_lines_are_cut() {
        let line = scrubber().line(&"x".repeat(10_000));
        assert_eq!(line.chars().count(), MAX_LINE + 1);
    }

    #[test]
    fn cut_through_a_drive_path_leaks_no_name() {
        let path = "/media/ana/ANA STICK/.aegis/repo";
        let prefix = "x".repeat(MAX_LINE - "/media/ana/ANA ST".len());
        let line = scrubber().line(&format!("{prefix}{path} ok"));
        for leak in ["ANA", "STI", "ana"] {
            assert!(!line.contains(leak), "{leak:?} left in: {line}");
        }
    }

    fn report(user: &str, logs: usize) -> String {
        let mut text = format!("{user}\n\nAegis 1.0.0\n{LOG_MARKER}\n");
        for i in 0..logs {
            text.push_str(&format!("line {i:04} {}\n", "y".repeat(60)));
        }
        text
    }

    #[test]
    fn links_fit_by_dropping_old_log_lines() {
        let text = report("It stopped after I unplugged it.", 300);
        for (to, limit) in [(SendTo::Github, GITHUB_LIMIT), (SendTo::Email, MAIL_LIMIT)] {
            let url = report_url(to, &text).unwrap();
            assert!(
                url.len() <= limit && url.len() > limit - 200,
                "{}",
                url.len()
            );
            assert!(allowed_url(&url), "{url}");
            assert!(url.contains("It%20stopped%20after%20I%20unplugged%20it."));
            assert!(url.contains("line%200299"), "newest line kept");
            assert!(!url.contains("line%200000"), "oldest line dropped");
            assert!(url.ends_with(&encode(ATTACH_HINT)));
        }
        let url = report_url(SendTo::Github, &report("short", 2)).unwrap();
        assert!(url.starts_with(
            "https://github.com/stcksmsh/aegis/issues/new?template=bug_report.yml&labels=bug&title="
        ));
        assert!(url.contains("line%200000") && url.contains("&body="));
    }

    #[test]
    fn user_text_is_never_trimmed() {
        let long = "word ".repeat(2000);
        assert_eq!(report_url(SendTo::Github, &report(&long, 10)), None);
        // Fits by mail only without the log; without a log marker nothing is trimmed.
        assert_eq!(report_url(SendTo::Email, &"x".repeat(2000)), None);
    }

    #[test]
    fn only_aegis_addresses_open() {
        assert!(allowed_url(
            "https://github.com/stcksmsh/aegis/issues/new?template=bug_report.yml&body=a%20b"
        ));
        assert!(allowed_url(
            "mailto:support.aegis@kostavukicevic.com?subject=x&body=y"
        ));
        assert!(allowed_url("https://github.com/sponsors/stcksmsh"));
        for bad in [
            "javascript:alert(1)",
            "https://evil.example/stcksmsh/aegis/issues/new?body=x",
            "https://github.com/someone/aegis/issues/new?body=x",
            "https://github.com/stcksmsh/aegis-fork/issues/new?body=x",
            "https://github.com/stcksmsh/aegis/issues/new.evil.example?body=x",
            "https://github.com/stcksmsh/aegis/issues/new?body=x#frag",
            "https://github.com/stcksmsh/aegis/issues/new?body=a b",
            "https://github.com/stcksmsh/aegis/issues/new?body=%zz",
            "https://github.com/stcksmsh/aegis/issues/new?",
            "mailto:someone@else.com?body=x",
            "mailto:support.aegis@kostavukicevic.com.evil.example?body=x",
            "mailto:support.aegis@kostavukicevic.com,other@x.com?body=x",
            "mailto:support.aegis@kostavukicevic.com?body=x&cc=a@b.c",
            "https://github.com/sponsors/stcksmsh/",
            "https://github.com/sponsors/stcksmsh?o=esb",
            "https://github.com/sponsors/stcksmsh#x",
            "https://github.com/sponsors/stcksmsh.evil.example",
            "https://github.com/sponsors/someone",
            "https://github.com/sponsors/",
            "http://github.com/sponsors/stcksmsh",
        ] {
            assert!(!allowed_url(bad), "{bad}");
        }
    }

    #[test]
    fn save_takes_only_txt_files() {
        let dir = std::env::temp_dir();
        assert!(is_txt(&dir.join("aegis-log.txt")));
        assert!(is_txt(&dir.join("aegis-log.TXT")));
        assert!(!is_txt(&dir.join("aegis-log.pdf")));
        assert!(!is_txt(&dir.join(".txt")));
        assert!(!is_txt(Path::new("aegis-log.txt")));
        assert!(!is_txt(&dir.join("no-such-folder-aegis").join("a.txt")));
    }

    #[test]
    fn no_log_yet_still_reports() {
        let dir = std::env::temp_dir().join(format!("aegis-report-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let lines = log_lines(Some(&dir));
        std::fs::write(dir.join("agent.log.2026-12-10"), "one\ntwo\n").unwrap();
        let later = log_lines(Some(&dir));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(lines.is_empty());
        assert_eq!(later, ["one", "two"]);
        let state = AgentRuntimeState::new(crate::config::AgentConfig::default(), None);
        let text = render(&state, &[], &scrubber());
        assert!(text.starts_with(&format!("Aegis {}\n", env!("CARGO_PKG_VERSION"))));
        assert!(text.contains(NO_LOG) && text.contains("Backups: 0"));
    }
}

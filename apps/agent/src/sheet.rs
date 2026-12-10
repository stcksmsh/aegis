//! Printable passphrase sheet for one backup: name, the passphrase (right after setup, while
//! the app still has it) or a blank to write it on, and restore steps, in the chosen language.
//! The app shows it and prints it itself (opening an .html file depends on whatever app the
//! desktop has for it). It may hold the passphrase, so it is only ever returned to the app:
//! never logged, never written to the drive or anywhere else.

pub struct SheetInfo<'a> {
    pub instance_id: &'a str,
    pub label: &'a str,
    pub drive_label: Option<&'a str>,
    pub created: &'a str,
    pub passphrase: Option<&'a str>,
    /// The passphrase is the recovery one: the sheet says so in its title and over the words.
    pub recovery: bool,
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

pub fn render(info: &SheetInfo) -> String {
    let label = esc(info.label);
    let drive = esc(info.drive_label.unwrap_or("—"));
    let id = esc(info.instance_id);
    let created = esc(info.created);
    // Translations come from volunteers: escaped like any other untrusted text.
    let t = |key: &str| esc(&crate::i18n::t(key));
    let lang = crate::i18n::language();
    let (title, pass) = if info.recovery {
        (t("sheet_title_recovery"), t("recovery_passphrase"))
    } else {
        (t("sheet_title"), t("passphrase"))
    };
    let (name, drive_h, id_h, printed) = (
        t("name"),
        t("drive"),
        t("sheet_backup_id"),
        t("sheet_printed"),
    );
    let (by_hand, warning) = (t("sheet_write_by_hand"), t("sheet_warning"));
    let pass_box = match info.passphrase {
        Some(p) => format!("<b>{pass}</b>\n<div class=\"pass\">{}</div>", esc(p)),
        None => format!(
            "<b>{pass}</b> {by_hand}\n<div class=\"blank\"></div><div class=\"blank\"></div>"
        ),
    };
    let steps: String = [
        crate::i18n::t("sheet_step_plug_in"),
        crate::i18n::tr(
            "sheet_step_with_aegis",
            &[("restore", &crate::i18n::t("restore"))],
        ),
        crate::i18n::tr(
            "sheet_step_without_aegis",
            &[("readme", &crate::i18n::t("kit_readme"))],
        ),
        crate::i18n::t("sheet_step_passphrase"),
    ]
    .iter()
    .map(|s| format!("<li>{}</li>\n", esc(s)))
    .collect();
    let restore_h = t("sheet_getting_files_back");
    format!(
        r#"<!doctype html>
<html lang="{lang}"><head><meta charset="utf-8"><title>{title} – {label}</title>
<style>
body {{ font: 14px/1.5 system-ui, sans-serif; max-width: 720px; margin: 32px auto; color: #000; }}
h1 {{ font-size: 22px; margin-bottom: 4px; }}
table {{ border-collapse: collapse; margin: 16px 0; }}
td {{ padding: 4px 16px 4px 0; vertical-align: top; }}
.blank {{ border-bottom: 1px solid #000; height: 36px; margin: 8px 0; }}
.pass {{ font-size: 26px; font-weight: 600; margin: 8px 0 12px; overflow-wrap: anywhere; }}
.box {{ border: 2px solid #000; padding: 12px 16px; margin: 16px 0; }}
ol {{ padding-left: 20px; }}
</style></head><body>
<h1>{title}</h1>
<table>
<tr><td>{name}</td><td><b>{label}</b></td></tr>
<tr><td>{drive_h}</td><td>{drive}</td></tr>
<tr><td>{id_h}</td><td><code>{id}</code></td></tr>
<tr><td>{printed}</td><td>{created}</td></tr>
</table>
<div class="box">
{pass_box}
{warning}
</div>
<h2>{restore_h}</h2>
<ol>
{steps}</ol>
</body></html>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet_of(passphrase: Option<&str>, recovery: bool) -> String {
        render(&SheetInfo {
            instance_id: "ab12",
            label: "<script>x</script> & Co",
            drive_label: None,
            created: "2026-11-20",
            passphrase,
            recovery,
        })
    }

    fn sheet(passphrase: Option<&str>) -> String {
        sheet_of(passphrase, false)
    }

    #[test]
    fn sheet_escapes_label() {
        let html = sheet(None);
        assert!(html.contains("&lt;script&gt;x&lt;/script&gt; &amp; Co"));
        assert!(!html.contains("<script>x"));
    }

    #[test]
    fn setup_sheet_shows_the_passphrase() {
        let html = sheet(Some("maple orbit <b>tundra"));
        assert!(html.contains(r#"<div class="pass">maple orbit &lt;b&gt;tundra</div>"#));
        assert!(!html.contains(r#"class="blank""#));
    }

    #[test]
    fn later_sheet_has_a_line_to_write_it_on() {
        let html = sheet(None);
        assert!(html.contains(r#"<div class="blank"></div>"#));
        assert!(!html.contains(r#"class="pass""#));
    }

    #[test]
    fn recovery_sheet_names_the_recovery_passphrase() {
        let html = sheet_of(Some("maple orbit tundra violin"), true);
        assert!(html.contains("<h1>Aegis backup – recovery passphrase sheet</h1>"));
        assert!(html.contains(
            "<b>Recovery passphrase</b>\n<div class=\"pass\">maple orbit tundra violin</div>"
        ));
    }

    #[test]
    fn everyday_sheet_keeps_its_titles() {
        let html = sheet(Some("maple orbit tundra violin"));
        assert!(html.contains("<h1>Aegis backup – passphrase sheet</h1>"));
        assert!(html.contains("<b>Passphrase</b>"));
        assert!(!html.contains("ecovery"));
    }
}

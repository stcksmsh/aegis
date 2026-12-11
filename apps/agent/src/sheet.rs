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

const LOGO: &str = include_str!("sheet_logo.svg");
/// A QR code for the Aegis page, made once (the address never changes) with:
/// python3 -c 'import qrcode; q=qrcode.QRCode(error_correction=qrcode.constants.ERROR_CORRECT_M, border=4); q.add_data("https://kostavukicevic.com/aegis/"); q.make(fit=True); m=q.get_matrix(); n=len(m); print(f"<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {n} {n}\" shape-rendering=\"crispEdges\" aria-hidden=\"true\"><path fill=\"#fff\" d=\"M0 0h{n}v{n}H0z\"/><path fill=\"#000\" d=\"" + "".join(f"M{x} {y}h1v1h-1z" for y, r in enumerate(m) for x, v in enumerate(r) if v) + "\"/></svg>")' > apps/agent/src/sheet_qr.svg
const QR: &str = include_str!("sheet_qr.svg");
/// The address in the QR code, as printed under it.
const HELP_URL: &str = "kostavukicevic.com/aegis";
const WARNING_ICON: &str = r##"<svg class="icon" viewBox="0 0 24 24" aria-hidden="true"><path d="M12 3 2 21h20Z" fill="none" stroke="#0B1116" stroke-width="2" stroke-linejoin="round"/><path d="M12 10v5" stroke="#0B1116" stroke-width="2.2" stroke-linecap="round"/><circle cx="12" cy="18" r="1.2" fill="#0B1116"/></svg>"##;

pub fn render(info: &SheetInfo) -> String {
    render_in(info, crate::i18n::language(), &crate::i18n::tr_in)
}

/// `text(lang, key, args)`: a translated text, like `i18n::tr_in`.
type Text<'a> = &'a dyn Fn(&str, &str, &[(&str, &str)]) -> String;

/// The sheet in `lang`. Whoever finds it (family, a helper) may not read that language, so
/// the headings, the warning, the steps and the blank sheet's hint also carry the English text,
/// smaller, under them.
fn render_in(info: &SheetInfo, lang: &str, text: Text) -> String {
    let label = esc(info.label);
    let drive = esc(info.drive_label.unwrap_or("—"));
    let id = esc(info.instance_id);
    let created = esc(info.created);
    // Translations come from volunteers: escaped like any other untrusted text.
    let raw = |l: &str, key: &str| text(l, key, &[]);
    // The English line is left out where it would say the same (English, or not translated).
    let both = |own: String, en: String| {
        if own == en {
            esc(&own)
        } else {
            format!(
                "{}<span class=\"en\" lang=\"en\">{}</span>",
                esc(&own),
                esc(&en)
            )
        }
    };
    let pair = |key: &str| both(raw(lang, key), raw("en", key));
    let (title_key, pass) = if info.recovery {
        ("sheet_title_recovery", pair("recovery_passphrase"))
    } else {
        ("sheet_title", pair("passphrase"))
    };
    let (title, plain_title) = (pair(title_key), esc(&raw(lang, title_key)));
    let (name, drive_h, id_h, printed) = (
        pair("name"),
        pair("drive"),
        pair("sheet_backup_id"),
        pair("sheet_printed"),
    );
    let warning = pair("sheet_warning");
    let pass_box = match info.passphrase {
        Some(p) => format!("<b>{pass}</b>\n<div class=\"pass\">{}</div>", esc(p)),
        None => format!(
            "<b>{pass}</b> <span class=\"hint\">{}</span>\n<div class=\"blank\"></div><div class=\"blank\"></div>",
            pair("sheet_write_by_hand")
        ),
    };
    let steps_in = |l: &str| {
        [
            raw(l, "sheet_step_plug_in"),
            text(
                l,
                "sheet_step_with_aegis",
                &[("restore", &raw(l, "restore"))],
            ),
            text(
                l,
                "sheet_step_without_aegis",
                &[("readme", &raw(l, "kit_readme"))],
            ),
            raw(l, "sheet_step_passphrase"),
        ]
    };
    let steps: String = steps_in(lang)
        .into_iter()
        .zip(steps_in("en"))
        .map(|(own, en)| format!("<li>{}</li>\n", both(own, en)))
        .collect();
    let restore_h = pair("sheet_getting_files_back");
    let help = pair("sheet_help_and_download");
    let lang = esc(lang);
    format!(
        r#"<!doctype html>
<html lang="{lang}"><head><meta charset="utf-8"><title>{plain_title} – {label}</title>
<style>
@page {{ margin: 14mm 16mm; }}
* {{ box-sizing: border-box; }}
html {{ background: #fff; }}
body {{
  max-width: 760px; margin: 0 auto; padding: 36px 44px 40px; color: #0B1116;
  font: 14px/1.45 system-ui, -apple-system, "Segoe UI", Roboto, "Noto Sans", "Helvetica Neue", Arial, sans-serif;
  -webkit-print-color-adjust: exact; print-color-adjust: exact;
}}
@media print {{ body {{ max-width: none; padding: 0; }} }}
.en {{ display: block; margin-top: 1px; color: #555; font-size: 0.8em; font-weight: 400; letter-spacing: 0; text-transform: none; }}
.brand {{ display: flex; align-items: center; gap: 10px; padding-bottom: 12px; border-bottom: 3px solid #0B1116; border-image: linear-gradient(90deg, #3BE0B6, #2F69FF) 1; }}
.brand svg {{ width: 30px; height: 30px; }}
.brand span {{ font-size: 21px; font-weight: 700; letter-spacing: 0.01em; }}
h1 {{ margin: 22px 0 14px; font-size: 25px; line-height: 1.2; letter-spacing: -0.01em; overflow-wrap: anywhere; }}
h1 .en {{ margin-top: 3px; font-size: 14px; }}
.details {{ width: 100%; border-collapse: collapse; table-layout: fixed; }}
.details th, .details td {{ padding: 7px 0; border-top: 1px solid #ccd1d6; text-align: left; vertical-align: top; overflow-wrap: anywhere; }}
.details tr:first-child th, .details tr:first-child td {{ border-top: 0; }}
.details th {{ width: 30%; padding-right: 16px; color: #555; font-size: 12.5px; font-weight: 500; }}
.details th .en {{ font-size: 11px; }}
.details .name {{ font-size: 21px; font-weight: 700; line-height: 1.25; }}
.details code {{ font: 13px/1.4 ui-monospace, "SF Mono", Menlo, Consolas, "DejaVu Sans Mono", monospace; }}
.secret {{ margin: 20px 0 12px; padding: 16px 22px 20px; border: 2.5px solid #0B1116; border-radius: 12px; break-inside: avoid; }}
.secret b {{ display: inline-block; font-size: 12px; letter-spacing: 0.08em; text-transform: uppercase; }}
.secret b .en {{ letter-spacing: 0.06em; text-transform: uppercase; }}
.hint {{ margin-left: 6px; color: #555; font-size: 12.5px; }}
/* Two languages: the heading and the hint side by side, each with its English line under it. */
html:not([lang="en"]) .secret b, html:not([lang="en"]) .hint {{ display: inline-block; vertical-align: top; line-height: 18px; }}
html:not([lang="en"]) .secret .en {{ line-height: 14px; }}
.pass {{
  margin-top: 10px; font: 600 27px/1.5 ui-monospace, "SF Mono", Menlo, Consolas, "DejaVu Sans Mono", monospace;
  word-spacing: 0.45em; overflow-wrap: anywhere;
}}
.blank {{ height: 15mm; border-bottom: 1.5px solid #0B1116; }}
.warning {{ display: flex; gap: 10px; margin: 0 0 6px; padding: 0 4px; font-size: 12.5px; line-height: 1.45; break-inside: avoid; }}
.icon {{ flex: none; width: 20px; height: 20px; margin-top: 1px; }}
.warning .en {{ margin-top: 3px; font-size: 11.5px; }}
.restore {{ display: flex; gap: 28px; align-items: flex-start; margin-top: 18px; break-inside: avoid; }}
.restore > div {{ flex: 1; min-width: 0; }}
h2 {{ margin: 0 0 12px; font-size: 17px; line-height: 1.25; }}
h2 .en {{ font-size: 12.5px; }}
ol {{ margin: 0; padding: 0; list-style: none; counter-reset: step; }}
li {{ position: relative; min-height: 26px; padding: 3px 0 12px 40px; counter-increment: step; overflow-wrap: anywhere; }}
li::before {{
  content: counter(step); position: absolute; left: 0; top: 0; width: 26px; height: 26px;
  border: 1.5px solid #0B1116; border-radius: 50%; font-size: 13px; font-weight: 700; line-height: 23px; text-align: center;
}}
li:not(:last-child)::after {{ content: ""; position: absolute; left: 12.25px; top: 30px; bottom: 4px; border-left: 1.5px solid #ccd1d6; }}
li .en {{ margin-top: 2px; font-size: 11.5px; }}
figure {{ flex: none; width: 42mm; margin: 0; text-align: center; }}
figure svg {{ display: block; width: 34mm; height: 34mm; margin: 0 auto 2px; }}
figcaption {{ font-size: 11px; line-height: 1.35; }}
figcaption .en {{ font-size: 10px; }}
figcaption .url {{ display: block; margin-top: 3px; font-size: 10.5px; font-weight: 600; white-space: nowrap; }}
</style></head><body>
<div class="brand">{LOGO}<span>Aegis</span></div>
<h1>{title}</h1>
<table class="details">
<tr><th scope="row">{name}</th><td class="name">{label}</td></tr>
<tr><th scope="row">{drive_h}</th><td>{drive}</td></tr>
<tr><th scope="row">{id_h}</th><td><code>{id}</code></td></tr>
<tr><th scope="row">{printed}</th><td>{created}</td></tr>
</table>
<div class="secret">
{pass_box}
</div>
<p class="warning">{WARNING_ICON}<span>{warning}</span></p>
<div class="restore">
<div>
<h2>{restore_h}</h2>
<ol>
{steps}</ol>
</div>
<figure>{QR}<figcaption>{help}<span class="url">{HELP_URL}</span></figcaption></figure>
</div>
</body></html>
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::i18n::tr_in;

    fn info<'a>(passphrase: Option<&'a str>, recovery: bool) -> SheetInfo<'a> {
        SheetInfo {
            instance_id: "ab12",
            label: "<script>x</script> & Co",
            drive_label: None,
            created: "2026-11-20",
            passphrase,
            recovery,
        }
    }

    fn sheet_of(passphrase: Option<&str>, recovery: bool) -> String {
        render_in(&info(passphrase, recovery), "en", &tr_in)
    }

    fn sheet(passphrase: Option<&str>) -> String {
        sheet_of(passphrase, false)
    }

    /// The headings, the hint, the warning and the steps, in `lang`, escaped as on the sheet.
    fn texts(lang: &str) -> Vec<String> {
        let t = |key: &str| tr_in(lang, key, &[]);
        let mut all: Vec<String> = [
            "sheet_title",
            "passphrase",
            "sheet_write_by_hand",
            "sheet_warning",
            "sheet_getting_files_back",
            "sheet_step_plug_in",
            "sheet_step_passphrase",
        ]
        .iter()
        .map(|k| t(k))
        .collect();
        all.push(tr_in(
            lang,
            "sheet_step_with_aegis",
            &[("restore", &t("restore"))],
        ));
        all.push(tr_in(
            lang,
            "sheet_step_without_aegis",
            &[("readme", &t("kit_readme"))],
        ));
        all.iter().map(|s| esc(s)).collect()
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

    #[test]
    fn other_languages_carry_the_english_text_too() {
        let html = render_in(&info(None, false), "sr", &tr_in);
        for (own, en) in texts("sr").iter().zip(texts("en")) {
            let line = format!("{own}<span class=\"en\" lang=\"en\">{en}</span>");
            assert!(html.contains(&line), "missing: {line}");
        }
    }

    #[test]
    fn blank_sheet_hint_carries_the_english_line_too() {
        let hint = |lang: &str| esc(&tr_in(lang, "sheet_write_by_hand", &[]));
        let html = render_in(&info(None, false), "sr", &tr_in);
        let line = format!(
            "<span class=\"hint\">{}<span class=\"en\" lang=\"en\">{}</span></span>",
            hint("sr"),
            hint("en")
        );
        assert!(html.contains(&line), "missing: {line}");
        // Not translated (falls back to English): the hint once, no English line.
        let untranslated = |l: &str, key: &str, args: &[(&str, &str)]| {
            let l = if key == "sheet_write_by_hand" {
                "en"
            } else {
                l
            };
            tr_in(l, key, args)
        };
        let html = render_in(&info(None, false), "sr", &untranslated);
        assert!(html.contains("<span class=\"hint\">(write it by hand):</span>"));
        // The passphrase is printed: nothing to write by hand.
        let html = render_in(&info(Some("maple orbit"), false), "sr", &tr_in);
        assert!(!html.contains("class=\"hint\""));
    }

    #[test]
    fn english_sheet_says_everything_once() {
        let html = sheet(None);
        assert!(!html.contains("class=\"en\""));
        // The title is also the window's title; on the page it is there once.
        for text in &texts("en")[1..] {
            assert_eq!(html.matches(text.as_str()).count(), 1, "{text}");
        }
        assert_eq!(
            html.matches("<h1>Aegis backup – passphrase sheet</h1>")
                .count(),
            1
        );
    }

    #[test]
    fn sheet_has_the_qr_code_and_its_address() {
        assert!(QR.starts_with("<svg") && QR.contains("<path fill=\"#000\" d=\"M4 4h1v1h-1z"));
        for lang in ["en", "sv"] {
            let html = render_in(&info(None, false), lang, &tr_in);
            assert!(html.contains(QR));
            assert!(html.contains(r#"<span class="url">kostavukicevic.com/aegis</span>"#));
        }
    }

    #[test]
    fn translations_stay_escaped() {
        let evil = |lang: &str, key: &str, _: &[(&str, &str)]| {
            format!("<script>\"{lang}\" & {key}</script>")
        };
        let html = render_in(&info(None, true), "xx", &evil);
        assert!(!html.contains("<script>"));
        let escaped = |lang: &str, key: &str| {
            format!("&lt;script&gt;&quot;{lang}&quot; &amp; {key}&lt;/script&gt;")
        };
        for key in [
            "sheet_warning",
            "sheet_write_by_hand",
            "recovery_passphrase",
            "sheet_getting_files_back",
            "sheet_step_plug_in",
        ] {
            let line = format!(
                "{}<span class=\"en\" lang=\"en\">{}</span>",
                escaped("xx", key),
                escaped("en", key)
            );
            assert!(html.contains(&line), "missing: {line}");
        }
    }

    /// Writes the real sheet in a few variants to target/sheet-preview/ for the UI gallery,
    /// when AEGIS_SHEET_PREVIEW is set. The words are made up.
    #[test]
    fn write_previews_for_the_gallery() {
        if std::env::var_os("AEGIS_SHEET_PREVIEW").is_none() {
            return;
        }
        let dir =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/sheet-preview");
        std::fs::create_dir_all(&dir).unwrap();
        let words = Some("maple orbit tundra violin");
        let sheet = |label, drive, passphrase, recovery| SheetInfo {
            instance_id: "3f9c2a71-5b0e-4d8a-9e61-c47b2d80f1a5",
            label,
            drive_label: Some(drive),
            created: "2026-12-10",
            passphrase,
            recovery,
        };
        let variants = [
            (
                "en",
                "en",
                sheet("Family photos", "SANDISK 64GB", words, false),
            ),
            (
                "sr",
                "sr",
                sheet("Породичне фотографије", "SANDISK 64GB", words, false),
            ),
            (
                "recovery",
                "en",
                sheet("Family photos", "SANDISK 64GB", words, true),
            ),
            (
                "blank",
                "en",
                sheet("Family photos", "SANDISK 64GB", None, false),
            ),
            (
                "sv-long",
                "sv",
                sheet(
                    "Mormors och morfars semesterbilder från Åre, Öland och Västerås 1998–2024",
                    "EXTERNAL-BACKUP-DRIVE-WITH-A-VERY-LONG-NAME-THAT-NEVER-ENDS",
                    words,
                    false,
                ),
            ),
        ];
        for (file, lang, info) in &variants {
            let html = render_in(info, lang, &tr_in);
            std::fs::write(dir.join(format!("{file}.html")), html).unwrap();
        }
    }
}

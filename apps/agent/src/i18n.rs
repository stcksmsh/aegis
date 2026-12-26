//! Translations. One i18next-style JSON file per language in `locales/` (the format Weblate and
//! Crowdin read); English is the source and the fallback for anything missing. Serbian Latin is
//! made from the Cyrillic file letter by letter, so translators keep only one Serbian file.
//! Every file is built in (see build.rs); a language is offered once it is nearly all
//! translated. The app's screens get the whole catalog from `GET /v1/i18n`.

use serde_json::Value;
use std::collections::HashMap;
use std::sync::{OnceLock, RwLock};

/// Every `locales/*.json` as (code, JSON), sorted by code.
const FILES: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/locales.rs"));
const EN: &str = include_str!("../../../locales/en.json");
#[cfg(test)]
const SR: &str = include_str!("../../../locales/sr.json");

/// Share of English's texts a language must have translated to be offered.
const MIN_TRANSLATED_PERCENT: usize = 95;

static CURRENT: RwLock<&'static str> = RwLock::new("en");

struct Language {
    code: &'static str,
    /// The language's name in itself ("Svenska"); its code when the file has none.
    name: String,
    /// Flattened texts, English underneath.
    strings: HashMap<String, String>,
}

/// Languages offered, in menu order: English first, then by code.
fn available() -> &'static [Language] {
    static ALL: OnceLock<Vec<Language>> = OnceLock::new();
    ALL.get_or_init(|| {
        let en = flatten(EN);
        let lang = |code: &'static str, own: HashMap<String, String>| Language {
            code,
            name: own
                .get("language_name")
                .cloned()
                .unwrap_or_else(|| code.to_string()),
            strings: overlay(&en, own),
        };
        let mut all = vec![lang("en", en.clone())];
        for (code, json) in FILES {
            // Serbian Latin is always made from Cyrillic, never read from a file of its own.
            if matches!(*code, "en" | "sr-Latn") {
                continue;
            }
            let mut own = flatten(json);
            if !qualifies(&en, &own) {
                continue;
            }
            if *code == "sr" {
                let mut latin: HashMap<_, _> =
                    own.iter().map(|(k, v)| (k.clone(), to_latin(v))).collect();
                // The file names the Cyrillic script; the Latin copy names its own.
                latin.insert("language_name".into(), "Srpski (latinica)".into());
                all.push(lang(code, own));
                all.push(lang("sr-Latn", latin));
            } else {
                // The drive's restore instructions exist only in English and Serbian (kit.rs),
                // so every other language points to the English README.txt.
                own.remove("kit_readme");
                all.push(lang(code, own));
            }
        }
        all
    })
}

/// Codes and own names of the languages the user can pick, in menu order.
pub fn languages() -> Vec<(&'static str, &'static str)> {
    available()
        .iter()
        .map(|l| (l.code, l.name.as_str()))
        .collect()
}

/// Whether `code` is a language the user can pick.
pub fn is_offered(code: &str) -> bool {
    available().iter().any(|l| l.code == code)
}

/// `key_few` -> `key`, for every plural form but `_other`.
fn plural_base(key: &str) -> Option<&str> {
    ["_zero", "_one", "_two", "_few", "_many"]
        .iter()
        .find_map(|s| key.strip_suffix(s))
}

/// At least `MIN_TRANSLATED_PERCENT` of English's texts are translated; a plural family counts
/// as one text, translated when its `_other` form is.
fn qualifies(en: &HashMap<String, String>, own: &HashMap<String, String>) -> bool {
    let texts: Vec<&String> = en
        .keys()
        .filter(|k| !plural_base(k).is_some_and(|b| en.contains_key(&format!("{b}_other"))))
        .collect();
    let done = texts.iter().filter(|k| own.contains_key(**k)).count();
    done * 100 >= texts.len() * MIN_TRANSLATED_PERCENT
}

/// `own` on top of English. English plural forms of a family the language translated are
/// dropped, so a form the language doesn't use falls back to its own `_other`, not to English.
fn overlay(en: &HashMap<String, String>, own: HashMap<String, String>) -> HashMap<String, String> {
    let mut map = en.clone();
    map.retain(|k, _| !plural_base(k).is_some_and(|b| own.contains_key(&format!("{b}_other"))));
    map.extend(own);
    map
}

/// Set the language from the saved choice; `None` or not offered = the computer's language.
pub fn set_language(choice: Option<&str>) {
    let lang = choice
        .and_then(|c| available().iter().find(|l| l.code == c))
        .map_or_else(system_language, |l| l.code);
    *CURRENT.write().unwrap_or_else(|e| e.into_inner()) = lang;
}

pub fn language() -> &'static str {
    *CURRENT.read().unwrap_or_else(|e| e.into_inner())
}

fn system_language() -> &'static str {
    let lang = from_locale(sys_locale::get_locale().as_deref().unwrap_or("en"));
    // Linux writes Serbian Latin as "sr_RS@latin", and sys-locale drops the "@latin".
    let latin = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .any(|v| std::env::var(v).is_ok_and(|s| s.contains("@latin")));
    if lang == "sr" && latin {
        "sr-Latn"
    } else {
        lang
    }
}

/// Map an OS locale ("sv-SE", "sv_FI.UTF-8", "sr_RS@latin", "sr-Latn-RS", "pt_BR") to an offered
/// language: the exact one if offered, else its main language, else English.
fn from_locale(locale: &str) -> &'static str {
    let l = locale.to_ascii_lowercase().replace('_', "-");
    let tag = l.split(['.', '@']).next().unwrap_or_default();
    let main = tag.split('-').next().unwrap_or_default();
    let want = if main == "sr" && (l.contains("latn") || l.contains("latin")) {
        "sr-latn"
    } else {
        main
    };
    let all = available();
    all.iter()
        .find(|x| x.code.eq_ignore_ascii_case(tag))
        .or_else(|| all.iter().find(|x| x.code.eq_ignore_ascii_case(want)))
        .map_or("en", |x| x.code)
}

/// Flattened catalog for `lang` ("a.b_one" keys), English underneath; English if not offered.
pub fn catalog(lang: &str) -> &'static HashMap<String, String> {
    let all = available();
    &all.iter()
        .find(|l| l.code == lang)
        .unwrap_or(&all[0])
        .strings
}

pub(crate) fn flatten(json: &str) -> HashMap<String, String> {
    fn walk(prefix: &str, v: &Value, out: &mut HashMap<String, String>) {
        match v {
            Value::Object(m) => {
                for (k, v) in m {
                    let key = if prefix.is_empty() {
                        k.clone()
                    } else {
                        format!("{prefix}.{k}")
                    };
                    walk(&key, v, out);
                }
            }
            // Empty = not translated yet (Weblate writes those): fall back to English.
            Value::String(s) if !s.is_empty() => {
                out.insert(prefix.to_string(), s.clone());
            }
            _ => {}
        }
    }
    let mut out = HashMap::new();
    walk(
        "",
        &serde_json::from_str(json).expect("locale file is valid JSON"),
        &mut out,
    );
    out
}

/// Text for `key` in the current language, with `{{name}}` filled from `args`.
pub fn tr(key: &str, args: &[(&str, &str)]) -> String {
    tr_in(language(), key, args)
}

/// `tr` in the language `lang` rather than the current one.
pub fn tr_in(lang: &str, key: &str, args: &[(&str, &str)]) -> String {
    let mut s = catalog(lang)
        .get(key)
        .cloned()
        .unwrap_or_else(|| key.to_string());
    for (name, value) in args {
        s = s.replace(&format!("{{{{{name}}}}}"), value);
    }
    s
}

pub fn t(key: &str) -> String {
    tr(key, &[])
}

/// Text that depends on a number (`key_one`, `key_few`, `key_other`); `{{count}}` is filled in.
pub fn tn(key: &str, count: u64, args: &[(&str, &str)]) -> String {
    let lang = language();
    let cat = catalog(lang);
    let form = plural_form(lang, count);
    let full = [format!("{key}_{form}"), format!("{key}_other")]
        .into_iter()
        .find(|k| cat.contains_key(k))
        .unwrap_or_else(|| key.to_string());
    let n = count.to_string();
    let mut all = vec![("count", n.as_str())];
    all.extend_from_slice(args);
    tr(&full, &all)
}

/// CLDR plural category for whole numbers: Serbian, else one/other. A form a language has no
/// text for falls back to its `_other` (see `overlay`).
fn plural_form(lang: &str, n: u64) -> &'static str {
    if lang.starts_with("sr") {
        match (n % 10, n % 100) {
            (1, m) if m != 11 => "one",
            (2..=4, m) if !(12..=14).contains(&m) => "few",
            _ => "other",
        }
    } else if n == 1 {
        "one"
    } else {
        "other"
    }
}

/// Serbian Cyrillic to Latin (exact in this direction).
pub fn to_latin(s: &str) -> String {
    let chars: Vec<char> = s.chars().collect();
    let mut out = String::with_capacity(s.len());
    for (i, c) in chars.iter().enumerate() {
        let next_upper = chars.get(i + 1).is_some_and(|n| n.is_uppercase());
        let pair = |cap: &str, lower: &str| {
            if next_upper {
                cap.to_string()
            } else {
                lower.to_string()
            }
        };
        let mapped = match c {
            'Љ' => pair("LJ", "Lj"),
            'Њ' => pair("NJ", "Nj"),
            'Џ' => pair("DŽ", "Dž"),
            'љ' => "lj".into(),
            'њ' => "nj".into(),
            'џ' => "dž".into(),
            _ => {
                let lower = c.to_lowercase().next().unwrap_or(*c);
                let l = match lower {
                    'а' => 'a',
                    'б' => 'b',
                    'в' => 'v',
                    'г' => 'g',
                    'д' => 'd',
                    'ђ' => 'đ',
                    'е' => 'e',
                    'ж' => 'ž',
                    'з' => 'z',
                    'и' => 'i',
                    'ј' => 'j',
                    'к' => 'k',
                    'л' => 'l',
                    'м' => 'm',
                    'н' => 'n',
                    'о' => 'o',
                    'п' => 'p',
                    'р' => 'r',
                    'с' => 's',
                    'т' => 't',
                    'ћ' => 'ć',
                    'у' => 'u',
                    'ф' => 'f',
                    'х' => 'h',
                    'ц' => 'c',
                    'ч' => 'č',
                    'ш' => 'š',
                    _ => {
                        out.push(*c);
                        continue;
                    }
                };
                if c.is_uppercase() {
                    l.to_uppercase().collect()
                } else {
                    l.to_string()
                }
            }
        };
        out.push_str(&mapped);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeSet;

    fn placeholders(s: &str) -> BTreeSet<String> {
        s.split("{{")
            .skip(1)
            .filter_map(|p| p.split_once("}}").map(|(n, _)| n.trim().to_string()))
            .collect()
    }

    fn base(key: &str) -> &str {
        for suffix in ["_zero", "_one", "_two", "_few", "_many", "_other"] {
            if let Some(b) = key.strip_suffix(suffix) {
                return b;
            }
        }
        key
    }

    #[test]
    fn serbian_matches_english() {
        let en = flatten(EN);
        let sr = flatten(SR);
        let en_bases: BTreeSet<&str> = en.keys().map(|k| base(k)).collect();
        let sr_bases: BTreeSet<&str> = sr.keys().map(|k| base(k)).collect();
        let missing: Vec<_> = en_bases.difference(&sr_bases).collect();
        let unknown: Vec<_> = sr_bases.difference(&en_bases).collect();
        assert!(missing.is_empty(), "missing in sr.json: {missing:?}");
        assert!(unknown.is_empty(), "not in en.json: {unknown:?}");
        for (k, v) in &sr {
            let en_v = en
                .get(k)
                .or_else(|| en.get(&format!("{}_other", base(k))))
                .unwrap_or_else(|| panic!("no English for {k}"));
            let mut want = placeholders(en_v);
            want.remove("count");
            let mut got = placeholders(v);
            got.remove("count");
            assert_eq!(got, want, "placeholders differ for {k}");
        }
    }

    #[test]
    fn erase_prompts_name_the_word_that_is_accepted() {
        // Only offered languages: a barely started file is never shown, so it must not fail CI.
        let mut checked = BTreeSet::new();
        for (code, _) in languages() {
            let strings = catalog(code);
            let get = |k: &str| {
                strings
                    .get(k)
                    .unwrap_or_else(|| panic!("{k} missing in en.json"))
            };
            let word = get("erase_word");
            for k in ["type_erase_to_confirm", "type_erase_in_the_box_to_confi"] {
                assert!(
                    get(k).contains(word.as_str()),
                    "{code}: {k} does not contain {word}"
                );
            }
            checked.insert(code);
        }
        for code in ["en", "sr", "sv"] {
            assert!(checked.contains(code), "{code} was not checked");
        }
    }

    #[test]
    fn latin_and_plurals() {
        assert_eq!(
            to_latin("Љиљана ЏЕП Ђорђе {{name}}"),
            "Ljiljana DŽEP Đorđe {{name}}"
        );
        assert_eq!(plural_form("sr", 1), "one");
        assert_eq!(plural_form("sr", 3), "few");
        assert_eq!(plural_form("sr", 12), "other");
        assert_eq!(plural_form("sr", 21), "one");
        assert_eq!(from_locale("sr_RS@latin"), "sr-Latn");
        assert_eq!(from_locale("sr-RS"), "sr");
        assert_eq!(from_locale("en-US"), "en");
        let names = languages();
        assert!(names.contains(&("sr", "Српски (ћирилица)")));
        assert!(names.contains(&("sr-Latn", "Srpski (latinica)")));
    }

    #[test]
    fn swedish_is_offered() {
        assert!(is_offered("sv"), "sv not offered: {:?}", languages());
        assert_eq!(catalog("sv")["language"], "Språk");
        assert_eq!(from_locale("sv-SE"), "sv");
        assert_eq!(from_locale("sv_FI.UTF-8"), "sv");
    }

    #[test]
    fn restore_instructions_name_a_file_on_the_drive() {
        assert_eq!(catalog("sv")["kit_readme"], "README.txt");
        assert_eq!(catalog("sr")["kit_readme"], "PROCITAJ.txt");
        assert_eq!(catalog("sr-Latn")["kit_readme"], "PROCITAJ.txt");
    }

    #[test]
    fn mostly_empty_files_are_not_offered() {
        // Also what `POST /v1/config` accepts for `language`; anything else is not saved.
        for code in ["fr", "xx", "../en", ""] {
            assert!(!is_offered(code), "{code} is offered");
        }
        assert_eq!(from_locale("fr_FR.UTF-8"), "en");
        assert_eq!(languages()[0], ("en", "English"));
    }

    #[test]
    fn qualifying_rule() {
        fn map(keys: &[&str]) -> HashMap<String, String> {
            keys.iter().map(|k| (k.to_string(), "x".into())).collect()
        }
        // 20 texts: 19 plain ones and one plural family.
        let plain: Vec<String> = (0..19).map(|i| format!("t{i}")).collect();
        let mut en_keys: Vec<&str> = plain.iter().map(String::as_str).collect();
        en_keys.extend(["n_one", "n_other"]);
        let en = map(&en_keys);
        // 19 of 20 = 95%, the family counted by its `_other` alone.
        let mut own_keys: Vec<&str> = plain[..18].iter().map(String::as_str).collect();
        own_keys.push("n_other");
        assert!(qualifies(&en, &map(&own_keys)));
        // The `_one` form alone does not count: 18 of 20 = 90%.
        own_keys.pop();
        own_keys.push("n_one");
        assert!(!qualifies(&en, &map(&own_keys)));
        // A form the language lacks falls back to its own `_other`, not to English.
        let merged = overlay(&en, map(&["n_other"]));
        assert!(!merged.contains_key("n_one"));
    }
}

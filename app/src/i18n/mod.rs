//! Minimal i18n: English source strings are the keys, `TABLE` (in `i18n/tr.rs`)
//! maps them to Turkish. Unknown strings fall back to English, so dynamic text
//! is never lost. `{}` in a key is a placeholder; see `t_dyn`.

pub mod tr;
pub mod tr_asm;
pub mod tr_debug;
pub mod tr_edit;
pub mod tr_nav;
pub mod tr_tour;

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

/// The main table, then one per feature module of the GUI.
pub static TABLES: &[&[(&str, &str)]] = &[
    crate::i18n::tr::TABLE,
    crate::i18n::tr_edit::TABLE,
    crate::i18n::tr_nav::TABLE,
    crate::i18n::tr_debug::TABLE,
    crate::i18n::tr_asm::TABLE,
    crate::i18n::tr_tour::TABLE,
];

pub fn entries() -> impl Iterator<Item = &'static (&'static str, &'static str)> {
    TABLES.iter().copied().flatten()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    En,
    Tr,
}

static LANG: AtomicU8 = AtomicU8::new(0);

pub fn set_lang(l: Lang) {
    LANG.store(if l == Lang::Tr { 1 } else { 0 }, Ordering::Relaxed);
}

pub fn lang() -> Lang {
    if LANG.load(Ordering::Relaxed) == 1 {
        Lang::Tr
    } else {
        Lang::En
    }
}

pub fn is_tr() -> bool {
    lang() == Lang::Tr
}

/// Resolve the language from the saved config value ("en"/"tr"/"") and the
/// locale values in order of priority (LC_ALL, LC_MESSAGES, LANG, OS language).
pub fn resolve(config_value: &str, env_values: &[Option<String>]) -> Lang {
    match config_value.trim().to_ascii_lowercase().as_str() {
        "tr" => return Lang::Tr,
        "en" => return Lang::En,
        _ => {}
    }
    for v in env_values.iter().flatten() {
        if v.is_empty() {
            continue;
        }
        return if v.to_ascii_lowercase().starts_with("tr") { Lang::Tr } else { Lang::En };
    }
    Lang::En
}

pub fn resolve_from_env(config_value: &str) -> Lang {
    let env: Vec<Option<String>> = ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .map(|k| std::env::var(k).ok())
        .chain([system_language()])
        .collect();
    resolve(config_value, &env)
}

/// Display language of the OS, where the locale variables are usually unset.
#[cfg(target_os = "windows")]
fn system_language() -> Option<String> {
    #[link(name = "kernel32")]
    extern "system" {
        fn GetUserDefaultUILanguage() -> u16;
    }
    const LANG_TURKISH: u16 = 0x1F;
    // The low 10 bits of a LANGID are the primary language.
    let primary = unsafe { GetUserDefaultUILanguage() } & 0x3FF;
    Some(if primary == LANG_TURKISH { "tr" } else { "en" }.into())
}

#[cfg(target_os = "macos")]
fn system_language() -> Option<String> {
    let out = std::process::Command::new("/usr/bin/defaults")
        .args(["read", "-g", "AppleLanguages"])
        .output()
        .ok()?;
    first_apple_language(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(any(target_os = "windows", target_os = "macos")))]
fn system_language() -> Option<String> {
    None
}

/// First entry of the list `defaults read -g AppleLanguages` prints.
#[cfg(any(target_os = "macos", test))]
fn first_apple_language(list: &str) -> Option<String> {
    list.lines()
        .map(|l| l.trim().trim_matches(|c| c == '"' || c == ',').to_string())
        .find(|l| l.starts_with(|c: char| c.is_ascii_alphabetic()))
}

pub fn code(l: Lang) -> &'static str {
    if l == Lang::Tr { "tr" } else { "en" }
}

fn exact() -> &'static HashMap<&'static str, &'static str> {
    static M: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    M.get_or_init(|| entries().copied().collect())
}

fn patterns() -> &'static Vec<(&'static str, &'static str)> {
    static P: OnceLock<Vec<(&'static str, &'static str)>> = OnceLock::new();
    P.get_or_init(|| entries().filter(|(k, _)| k.contains("{}")).copied().collect())
}

/// Translate a fixed English string. Returns the input when no translation exists.
pub fn t(s: &str) -> Cow<'_, str> {
    if lang() == Lang::Tr {
        if let Some(v) = exact().get(s) {
            return Cow::Borrowed(v);
        }
    }
    Cow::Borrowed(s)
}

/// Like `t`, but also matches already-formatted text against `{}` patterns
/// (e.g. key "Saved: {}" matches "Saved: a.asm" and yields "Kaydedildi: a.asm").
pub fn t_dyn(s: &str) -> Cow<'_, str> {
    if lang() != Lang::Tr {
        return Cow::Borrowed(s);
    }
    if let Some(v) = exact().get(s) {
        return Cow::Borrowed(v);
    }
    for (key, val) in patterns() {
        if let Some(caps) = match_pattern(key, s) {
            let mut out = String::new();
            let mut it = caps.into_iter();
            let mut rest = *val;
            while let Some(i) = rest.find("{}") {
                out.push_str(&rest[..i]);
                out.push_str(it.next().unwrap_or(""));
                rest = &rest[i + 2..];
            }
            out.push_str(rest);
            return Cow::Owned(out);
        }
    }
    Cow::Borrowed(s)
}

/// Match `text` against `pat` where each `{}` captures any text. Returns captures.
fn match_pattern<'a>(pat: &str, text: &'a str) -> Option<Vec<&'a str>> {
    let parts: Vec<&str> = pat.split("{}").collect();
    let first = parts[0];
    let last = parts[parts.len() - 1];
    if !text.starts_with(first) {
        return None;
    }
    let mut pos = first.len();
    let mut caps = Vec::new();
    for part in &parts[1..parts.len() - 1] {
        let off = text[pos..].find(part)?;
        caps.push(&text[pos..pos + off]);
        pos += off + part.len();
    }
    if text.len() < pos + last.len() || !text[pos..].ends_with(last) {
        return None;
    }
    caps.push(&text[pos..text.len() - last.len()]);
    Some(caps)
}

/// Translate `key` and fill each `{}` with the given arguments in order.
pub fn tf(key: &str, args: &[&str]) -> String {
    let s = t(key);
    let mut out = String::new();
    let mut it = args.iter();
    let mut rest: &str = &s;
    while let Some(i) = rest.find("{}") {
        out.push_str(&rest[..i]);
        out.push_str(it.next().copied().unwrap_or(""));
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(v: &[&str]) -> Vec<Option<String>> {
        v.iter().map(|s| if s.is_empty() { None } else { Some(s.to_string()) }).collect()
    }

    #[test]
    fn language_resolution() {
        assert_eq!(resolve("tr", &env(&["en_US.UTF-8"])), Lang::Tr);
        assert_eq!(resolve("en", &env(&["tr_TR.UTF-8"])), Lang::En);
        assert_eq!(resolve("", &env(&["", "", "tr_TR.UTF-8"])), Lang::Tr);
        assert_eq!(resolve("", &env(&["de_DE.UTF-8", "", "tr_TR.UTF-8"])), Lang::En);
        assert_eq!(resolve("", &env(&["", "", ""])), Lang::En);
        assert_eq!(resolve("xx", &env(&["tr_TR"])), Lang::Tr);
    }

    #[test]
    fn apple_language_list() {
        let list = "(\n    \"tr-TR\",\n    \"en-US\"\n)\n";
        assert_eq!(first_apple_language(list).as_deref(), Some("tr-TR"));
        assert_eq!(first_apple_language("(\n    tr,\n    en\n)\n").as_deref(), Some("tr"));
        assert_eq!(first_apple_language(""), None);
    }

    #[test]
    fn every_key_has_a_real_translation() {
        let mut seen = std::collections::HashSet::new();
        for (en, tr) in entries() {
            assert!(!en.is_empty() && !tr.is_empty(), "empty entry for {en:?}");
            assert!(seen.insert(*en), "duplicate key {en:?}");
            assert_eq!(
                en.matches("{}").count(),
                tr.matches("{}").count(),
                "placeholder count mismatch for {en:?}"
            );
        }
    }

    #[test]
    fn placeholder_keys_are_found_by_tf() {
        // `tf` looks its key up unformatted, so keys with `{}` must be in the exact map too.
        for (en, tr) in entries() {
            assert_eq!(exact().get(en), Some(tr));
        }
    }

    #[test]
    fn pattern_matching() {
        assert_eq!(match_pattern("Saved: {}", "Saved: a.asm"), Some(vec!["a.asm"]));
        assert_eq!(match_pattern("Ln {}, Col {}", "Ln 3, Col 4"), Some(vec!["3", "4"]));
        assert_eq!(match_pattern("Saved: {}", "Opened: x"), None);
    }
}

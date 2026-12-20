//! User key assignments: defaults plus the overrides kept in `settings.json`.
//!
//! An override replaces every default key of a command; an empty list unbinds it. Keys are
//! written like `"ctrl+shift+f"`; the key itself may be `+`.

use std::collections::BTreeMap;

use crate::commands::{CommandId, KeyTrie, WhenExpr};
use crate::KeyStroke;

pub type Overrides = BTreeMap<String, Vec<String>>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyEntry {
    pub keys: KeyStroke,
    pub command: CommandId,
    pub when: WhenExpr,
}

/// Parses `"ctrl+shift+f"`.
pub fn parse_keys(s: &str) -> Option<KeyStroke> {
    let (mut rest, mut ctrl, mut shift, mut alt) = (s.trim(), false, false, false);
    loop {
        let lower = rest.to_ascii_lowercase();
        if lower.starts_with("ctrl+") && rest.len() > 5 {
            (rest, ctrl) = (&rest[5..], true);
        } else if lower.starts_with("shift+") && rest.len() > 6 {
            (rest, shift) = (&rest[6..], true);
        } else if lower.starts_with("alt+") && rest.len() > 4 {
            (rest, alt) = (&rest[4..], true);
        } else {
            break;
        }
    }
    (!rest.is_empty()).then(|| KeyStroke::new(rest, ctrl, shift, alt))
}

/// `"ctrl+shift+f"` -> `"Ctrl+Shift+F"`.
pub fn label(ks: &KeyStroke) -> String {
    let mut up = true;
    ks.to_string()
        .chars()
        .map(|c| {
            let out = if up { c.to_ascii_uppercase() } else { c };
            up = c == '+';
            out
        })
        .collect()
}

/// Ctrl+Alt is what AltGr sends on Windows, so it is never a shortcut.
pub fn is_reserved(ks: &KeyStroke) -> bool {
    ks.ctrl && ks.alt
}

/// Defaults of the built-in commands plus `extra` (command, keys) pairs of the feature modules.
pub fn default_entries<'a>(extra: impl Iterator<Item = (CommandId, &'a str)>) -> Vec<KeyEntry> {
    let mut out: Vec<KeyEntry> = KeyTrie::default_ide_keymap()
        .entries()
        .into_iter()
        .map(|(keys, command, when)| KeyEntry { keys, command, when })
        .collect();
    out.extend(extra.filter_map(|(command, k)| Some(KeyEntry { keys: parse_keys(k)?, command, when: WhenExpr::Always })));
    out
}

/// `commands` maps ids to the `'static` ids the entries use; ids it does not know are skipped.
pub fn apply_overrides(mut entries: Vec<KeyEntry>, overrides: &Overrides, commands: &[CommandId]) -> Vec<KeyEntry> {
    for (id, keys) in overrides {
        let Some(&command) = commands.iter().find(|c| **c == id) else { continue };
        let when = entries.iter().find(|e| e.command == command).map_or(WhenExpr::Always, |e| e.when);
        entries.retain(|e| e.command != command);
        entries.extend(keys.iter().filter_map(|k| parse_keys(k)).filter(|ks| !is_reserved(ks)).map(|keys| KeyEntry {
            keys,
            command,
            when,
        }));
    }
    entries
}

pub fn build_trie(entries: &[KeyEntry]) -> KeyTrie {
    let mut trie = KeyTrie::default();
    for e in entries {
        trie.bind(&[e.keys.clone()], e.command, e.when);
    }
    trie
}

fn overlap(a: WhenExpr, b: WhenExpr) -> bool {
    !matches!((a, b), (WhenExpr::DebugActive, WhenExpr::NotDebugActive) | (WhenExpr::NotDebugActive, WhenExpr::DebugActive))
}

/// Keys bound to two or more different commands that can be active together.
pub fn conflicts(entries: &[KeyEntry]) -> Vec<(KeyStroke, Vec<CommandId>)> {
    let mut out: Vec<(KeyStroke, Vec<CommandId>)> = Vec::new();
    for (i, a) in entries.iter().enumerate() {
        for b in &entries[i + 1..] {
            if a.keys == b.keys && a.command != b.command && overlap(a.when, b.when) {
                match out.iter_mut().find(|(k, _)| *k == a.keys) {
                    Some((_, v)) => {
                        for c in [a.command, b.command] {
                            if !v.contains(&c) {
                                v.push(c);
                            }
                        }
                    }
                    None => out.push((a.keys.clone(), vec![a.command, b.command])),
                }
            }
        }
    }
    out
}

/// Commands that would share `keys` with another command if `command` took them.
pub fn conflicts_with(entries: &[KeyEntry], command: &str, keys: &KeyStroke) -> Vec<CommandId> {
    let mut v: Vec<CommandId> = entries.iter().filter(|e| e.keys == *keys && e.command != command).map(|e| e.command).collect();
    v.dedup();
    v
}

/// Key labels of `command` as shown in menus; the first key only.
pub fn menu_label(entries: &[KeyEntry], command: &str) -> Option<String> {
    entries.iter().find(|e| e.command == command).map(|e| label(&e.keys))
}

/// The full effective keymap as JSON: `{"edit.find": ["ctrl+f", "ctrl+h"], ...}`.
pub fn export_json(entries: &[KeyEntry]) -> String {
    let mut map: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for e in entries {
        map.entry(e.command).or_default().push(e.keys.to_string());
    }
    serde_json::to_string_pretty(&map).unwrap_or_default()
}

/// Reads a keymap file; values are one key or a list. Returns the overrides that differ from
/// `defaults`; commands the file does not mention keep their keys.
pub fn import_json(text: &str, defaults: &[KeyEntry]) -> Result<Overrides, String> {
    let v: serde_json::Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let obj = v.as_object().ok_or("the keymap must be a JSON object")?;
    let mut out = Overrides::new();
    for (id, val) in obj {
        let keys: Vec<String> = match val {
            serde_json::Value::String(s) if s.is_empty() => vec![],
            serde_json::Value::String(s) => vec![s.clone()],
            serde_json::Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
            _ => return Err(format!("{id}: expected a key or a list of keys")),
        };
        let mut parsed = Vec::new();
        for k in &keys {
            let ks = parse_keys(k).ok_or_else(|| format!("{id}: bad key '{k}'"))?;
            if is_reserved(&ks) {
                return Err(format!("{id}: '{k}' uses Ctrl+Alt, which AltGr needs"));
            }
            parsed.push(ks.to_string());
        }
        let mut cur: Vec<String> = defaults.iter().filter(|e| e.command == id).map(|e| e.keys.to_string()).collect();
        let (mut a, mut b) = (parsed.clone(), cur.clone());
        a.sort();
        b.sort();
        if a != b {
            cur = parsed;
            out.insert(id.clone(), cur);
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn defaults() -> Vec<KeyEntry> {
        default_entries([("edit.fontLarger", "ctrl+shift+="), ("zen", "f11")].into_iter())
    }

    #[test]
    fn parses_and_labels_keys() {
        assert_eq!(parse_keys("Ctrl+Shift+F"), Some(KeyStroke::new("f", true, true, false)));
        assert_eq!(parse_keys("ctrl++"), Some(KeyStroke::new("+", true, false, false)));
        assert_eq!(label(&parse_keys("ctrl+shift+=").unwrap()), "Ctrl+Shift+=");
        assert_eq!(parse_keys(""), None);
    }

    #[test]
    fn defaults_have_no_conflicts_and_zoom_keeps_ctrl_plus() {
        let d = defaults();
        assert!(conflicts(&d).is_empty(), "{:?}", conflicts(&d));
        assert!(d.iter().any(|e| e.command == "view.zoomIn" && e.keys == KeyStroke::new("+", true, true, false)));
    }

    #[test]
    fn override_replaces_all_keys_and_unbinds() {
        let d = defaults();
        let ids: Vec<CommandId> = d.iter().map(|e| e.command).collect();
        let mut o = Overrides::new();
        o.insert("edit.find".into(), vec!["ctrl+alt+f".into(), "f7".into()]);
        o.insert("edit.joinLines".into(), vec![]);
        let e = apply_overrides(d, &o, &ids);
        let find: Vec<_> = e.iter().filter(|x| x.command == "edit.find").collect();
        assert_eq!(find.len(), 1, "ctrl+alt is dropped, ctrl+h replaced");
        assert_eq!(find[0].keys, KeyStroke::new("f7", false, false, false));
        assert!(menu_label(&e, "edit.joinLines").is_none());
        let trie = build_trie(&e);
        assert_eq!(
            trie.resolve(&[KeyStroke::new("f7", false, false, false)], &Default::default()),
            crate::commands::KeyResolveResult::Matched("edit.find")
        );
    }

    #[test]
    fn detects_conflicts_but_not_debug_pairs() {
        let mut d = defaults();
        d.push(KeyEntry { keys: KeyStroke::new("f3", false, false, false), command: "x", when: WhenExpr::Always });
        let c = conflicts(&d);
        assert_eq!(c.len(), 1);
        assert_eq!(c[0].0, KeyStroke::new("f3", false, false, false));
        assert_eq!(conflicts_with(&d, "x", &c[0].0), vec!["edit.findNext"]);
    }

    #[test]
    fn json_round_trip_gives_no_overrides_and_edits_give_some() {
        let d = defaults();
        let text = export_json(&d);
        assert!(import_json(&text, &d).unwrap().is_empty());
        let o = import_json(r#"{"edit.find": "f7", "edit.joinLines": "", "zen": ["f11"]}"#, &d).unwrap();
        assert_eq!(o.len(), 2);
        assert_eq!(o["edit.find"], vec!["f7"]);
        assert!(o["edit.joinLines"].is_empty());
        assert!(import_json(r#"{"edit.find": "ctrl+alt+x"}"#, &d).is_err());
        assert!(import_json("[1]", &d).is_err());
    }
}

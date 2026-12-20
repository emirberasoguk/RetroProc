use std::collections::BTreeMap;
use std::path::Path;

use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CursorStyle {
    #[default]
    Bar,
    Block,
    Underline,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct EditorSettings {
    pub font_size: u32,
    pub zoom_percent: u32,
    pub font_family: String,
    pub tab_size: usize,
    pub use_spaces: bool,
    pub word_wrap: bool,
    pub auto_indent: bool,
    pub line_numbers: bool,
    /// Extra pixels above and below each line.
    pub line_spacing: u32,
    /// Extra pixels between characters.
    pub letter_spacing: u32,
    pub cursor_style: CursorStyle,
    /// Column of the vertical ruler; 0 for none.
    pub ruler_column: u32,
    /// A paste longer than this many KiB asks first; 0 never asks.
    pub large_paste_kb: u32,
    /// Key assignments that differ from the defaults: command id -> keys (empty = unbound).
    pub keymap: BTreeMap<String, Vec<String>>,
    /// On/off settings of the feature modules that differ from their default.
    pub toggles: BTreeMap<String, bool>,
}

impl Default for EditorSettings {
    fn default() -> Self {
        Self {
            font_size: 12,
            zoom_percent: 100,
            font_family: "Menlo, Consolas, DejaVu Sans Mono, Courier New, monospace".into(),
            tab_size: 4,
            use_spaces: true,
            word_wrap: false,
            auto_indent: true,
            line_numbers: true,
            line_spacing: 0,
            letter_spacing: 0,
            cursor_style: CursorStyle::Bar,
            ruler_column: 0,
            large_paste_kb: 256,
            keymap: BTreeMap::new(),
            toggles: BTreeMap::new(),
        }
    }
}

impl EditorSettings {
    pub fn load_from_str(json: &str) -> Self {
        serde_json::from_str(json).unwrap_or_default()
    }

    pub fn to_json_pretty(&self) -> String {
        serde_json::to_string_pretty(self).unwrap_or_else(|_| "{}".into())
    }

    pub fn zoom_in(&mut self) {
        self.zoom_percent = (self.zoom_percent + 10).min(300);
    }

    pub fn zoom_out(&mut self) {
        self.zoom_percent = self.zoom_percent.saturating_sub(10).max(50);
    }

    pub fn zoom_reset(&mut self) {
        self.zoom_percent = 100;
    }

    pub fn effective_font_px(&self) -> u32 {
        ((self.font_size as f64 * (self.zoom_percent as f64 / 100.0)).round() as u32).clamp(6, 48)
    }
}

impl EditorSettings {
    /// Clamps hand-edited values into the range the editor can show.
    pub fn sanitize(&mut self) {
        self.font_size = self.font_size.clamp(6, 48);
        self.zoom_percent = self.zoom_percent.clamp(50, 300);
        self.tab_size = self.tab_size.clamp(1, 16);
        self.line_spacing = self.line_spacing.min(20);
        self.letter_spacing = self.letter_spacing.min(10);
        self.ruler_column = self.ruler_column.min(400);
        if self.font_family.trim().is_empty() {
            self.font_family = Self::default().font_family;
        }
    }

    /// Font size without touching the zoom.
    pub fn font_larger(&mut self) {
        self.font_size = (self.font_size + 1).min(48);
    }

    pub fn font_smaller(&mut self) {
        self.font_size = self.font_size.saturating_sub(1).max(6);
    }

    pub fn font_reset(&mut self) {
        self.font_size = Self::default().font_size;
    }
}

/// A CSS `font-family` value for `family` (a comma separated list). Names are quoted, and
/// `monospace` is added last so a missing font still shows a fixed-width one.
pub fn css_font_stack(family: &str) -> String {
    let mut names: Vec<String> = family
        .split(',')
        .map(|n| n.trim().trim_matches(['"', '\'']).trim().to_string())
        .filter(|n| !n.is_empty() && !n.contains(['"', '\\', ';', '{', '}']))
        .collect();
    if !names.iter().any(|n| n.eq_ignore_ascii_case("monospace")) {
        names.push("monospace".into());
    }
    names
        .iter()
        .map(|n| if n.eq_ignore_ascii_case("monospace") { "monospace".to_string() } else { format!("\"{n}\"") })
        .collect::<Vec<_>>()
        .join(", ")
}

/// Result of reading `settings.json`.
#[derive(Debug)]
pub struct LoadedSettings {
    pub settings: EditorSettings,
    /// False when there is no file yet, so the caller may migrate older settings.
    pub found: bool,
    /// Something the user should hear about; the file was kept, bad parts were defaulted.
    pub warning: Option<String>,
}

/// Reads settings from `text`. A bad value falls back to its default on its own; text that is
/// not a JSON object gives all defaults. The result is always usable.
pub fn parse_settings(text: &str) -> (EditorSettings, Option<String>) {
    let Ok(Value::Object(file)) = serde_json::from_str::<Value>(text) else {
        return (EditorSettings::default(), Some("settings.json is not valid JSON; using the defaults".into()));
    };
    let mut cur = serde_json::to_value(EditorSettings::default()).unwrap_or_default();
    let mut bad = Vec::new();
    for (k, v) in file {
        let mut trial = cur.clone();
        trial[&k] = v;
        if serde_json::from_value::<EditorSettings>(trial.clone()).is_ok() {
            cur = trial;
        } else {
            bad.push(k);
        }
    }
    let mut s: EditorSettings = serde_json::from_value(cur).unwrap_or_default();
    s.sanitize();
    let warning = (!bad.is_empty()).then(|| format!("settings.json: invalid value for {}; using the defaults", bad.join(", ")));
    (s, warning)
}

/// Loads `path`. A file that cannot be read as JSON is copied to `<path>.bad` first, so a later
/// save does not destroy the user's edits.
pub fn load_settings_file(path: &Path) -> LoadedSettings {
    let text = match crate::session::read_capped(path) {
        Ok(t) => t,
        Err(_) if !path.exists() => {
            return LoadedSettings { settings: EditorSettings::default(), found: false, warning: None };
        }
        Err(e) => {
            return LoadedSettings {
                settings: EditorSettings::default(),
                found: true,
                warning: Some(format!("settings.json could not be read ({e}); using the defaults")),
            };
        }
    };
    let (settings, mut warning) = parse_settings(&text);
    if serde_json::from_str::<Value>(&text).is_err() {
        let mut bad = path.as_os_str().to_os_string();
        bad.push(".bad");
        if std::fs::write(&bad, &text).is_ok() {
            warning = Some(format!("settings.json is not valid JSON; using the defaults (your file is kept as {})", Path::new(&bad).display()));
        }
    }
    LoadedSettings { settings, found: true, warning }
}

pub fn save_settings_file(path: &Path, settings: &EditorSettings) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    crate::session::write_atomic(path, settings.to_json_pretty().as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn partial_file_keeps_defaults_and_bad_values_fall_back() {
        let (s, w) = parse_settings(r#"{"font_size": 16, "tab_size": "wide", "cursor_style": "block", "mystery": 1}"#);
        assert_eq!((s.font_size, s.tab_size, s.cursor_style), (16, 4, CursorStyle::Block));
        assert!(w.unwrap().contains("tab_size"));
        let (s, w) = parse_settings(r#"{"font_size": 500, "line_spacing": 99}"#);
        assert_eq!((s.font_size, s.line_spacing), (48, 20));
        assert!(w.is_none());
    }

    #[test]
    fn broken_file_is_kept_and_defaults_used() {
        let d = std::env::temp_dir().join(format!("emu8086-set-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let p = d.join("settings.json");
        assert!(!load_settings_file(&p).found);
        std::fs::write(&p, "{ not json").unwrap();
        let l = load_settings_file(&p);
        assert!(l.found && l.warning.is_some());
        assert_eq!(l.settings, EditorSettings::default());
        assert_eq!(std::fs::read_to_string(d.join("settings.json.bad")).unwrap(), "{ not json");
        let mut s = EditorSettings::default();
        s.font_size = 20;
        s.toggles.insert("x".into(), true);
        save_settings_file(&p, &s).unwrap();
        assert_eq!(load_settings_file(&p).settings, s);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn font_stack_is_quoted_and_falls_back_to_monospace() {
        assert_eq!(css_font_stack("DejaVu Sans Mono, 'Fira Code'"), "\"DejaVu Sans Mono\", \"Fira Code\", monospace");
        assert_eq!(css_font_stack("monospace"), "monospace");
        assert_eq!(css_font_stack(""), "monospace");
        assert_eq!(css_font_stack("a;} body {x"), "monospace");
    }

    #[test]
    fn font_size_is_independent_of_zoom() {
        let mut s = EditorSettings::default();
        s.font_larger();
        assert_eq!((s.font_size, s.zoom_percent), (13, 100));
        s.font_reset();
        assert_eq!(s.font_size, 12);
    }
}

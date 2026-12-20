use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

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

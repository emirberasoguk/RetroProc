//! Open tabs, editor settings and code history kept between runs, plus crash-recovery snapshots.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{EditorSettings, EditorTab, Recording, Selection, TabManager};

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SessionTab {
    pub title: String,
    pub path: Option<String>,
    /// Text of an untitled tab. Tabs with a path are read back from disk.
    pub text: Option<String>,
    pub cursor: usize,
    /// Code history (`Recording::to_value`) of an untitled tab.
    pub history: Option<Value>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Session {
    pub tabs: Vec<SessionTab>,
    pub active: usize,
    pub settings: EditorSettings,
    /// Code history of files, keyed by path. Also keeps files that are no longer open.
    pub histories: BTreeMap<String, Value>,
}

impl Session {
    pub fn from_json(json: &str) -> Option<Self> {
        serde_json::from_str(json).ok()
    }

    pub fn to_json(&self) -> String {
        serde_json::to_string(self).unwrap_or_default()
    }

    /// Takes the tabs as they are after the unsaved-changes prompt: a tab still dirty is one the
    /// user chose not to save, so its unsaved text and history are dropped. Untitled ones go away,
    /// files come back as they are on disk.
    pub fn capture(tabs: &TabManager, settings: &EditorSettings, mut histories: BTreeMap<String, Value>) -> Self {
        let mut out = Vec::new();
        let mut active = 0;
        for (i, tab) in tabs.tabs.iter().enumerate() {
            let dirty = tab.is_dirty();
            if dirty && tab.path.is_none() {
                continue;
            }
            if i == tabs.active_idx {
                active = out.len();
            }
            let history = (!dirty).then(|| tab.recording.to_value(&tab.title));
            if let (Some(path), Some(h)) = (&tab.path, &history) {
                histories.insert(path.clone(), h.clone());
            }
            out.push(SessionTab {
                title: tab.title.clone(),
                path: tab.path.clone(),
                text: tab.path.is_none().then(|| tab.text()),
                cursor: tab.selection.primary().head,
                history: if tab.path.is_none() { history } else { None },
            });
        }
        Self { tabs: out, active, settings: settings.clone(), histories }
    }

    /// Rebuilds the tabs. `read_file` returns `None` for a file that is gone; that tab is skipped.
    pub fn restore_tabs(&self, read_file: impl Fn(&str) -> Option<String>) -> Option<TabManager> {
        let mut mgr = TabManager { next_id: 1, tabs: Vec::new(), active_idx: 0 };
        for (i, st) in self.tabs.iter().enumerate() {
            let text = match &st.path {
                Some(p) => match read_file(p) {
                    Some(t) => t,
                    None => continue,
                },
                None => st.text.clone().unwrap_or_default(),
            };
            if i == self.active {
                mgr.active_idx = mgr.tabs.len();
            }
            let id = mgr.next_id;
            mgr.next_id += 1;
            let mut tab = EditorTab::new(id, st.title.clone(), st.path.clone(), &text);
            let mut sel = Selection::point(st.cursor);
            sel.clamp(tab.doc.len_chars());
            tab.selection = sel;
            let stored = st.history.as_ref().or_else(|| st.path.as_ref().and_then(|p| self.histories.get(p)));
            if let Some(rec) = stored.and_then(|v| matching_recording(v, &text)) {
                tab.recording = rec;
            }
            mgr.tabs.push(tab);
        }
        if mgr.tabs.is_empty() {
            return None;
        }
        mgr.active_idx = mgr.active_idx.min(mgr.tabs.len() - 1);
        Some(mgr)
    }
}

/// A stored history, if it ends with `text`. A file changed elsewhere starts a fresh history.
pub fn matching_recording(v: &Value, text: &str) -> Option<Recording> {
    let (_, rec) = Recording::from_value(v).ok()?;
    (rec.text_at(rec.events.len()) == text).then_some(rec)
}

/// Unsaved text of the dirty tabs, written periodically so a crash loses little.
pub fn recovery_snapshot(tabs: &TabManager) -> Vec<SessionTab> {
    tabs.tabs
        .iter()
        .filter(|t| t.is_dirty())
        .map(|t| SessionTab {
            title: t.title.clone(),
            path: t.path.clone(),
            text: Some(t.text()),
            cursor: t.selection.primary().head,
            history: None,
        })
        .collect()
}

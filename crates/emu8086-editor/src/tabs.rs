use std::time::{Duration, Instant};

use ropey::Rope;

use crate::{EditSource, FileMeta, History, Recording, Selection, Transaction};

#[derive(Debug, Clone)]
pub struct EditorTab {
    pub id: usize,
    pub title: String,
    pub path: Option<String>,
    pub doc: Rope,
    pub selection: Selection,
    pub history: History,
    pub recording: Recording,
    pub saved_revision: usize,
    /// How the file was stored on disk (encoding, line end).
    pub file: FileMeta,
}

impl EditorTab {
    pub fn new(id: usize, title: String, path: Option<String>, text: &str) -> Self {
        Self {
            id,
            title,
            path,
            doc: Rope::from_str(text),
            selection: Selection::default(),
            history: History::default(),
            recording: Recording::new(text),
            saved_revision: 0,
            file: FileMeta::default(),
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.history.current_revision() != self.saved_revision
    }

    pub fn text(&self) -> String {
        self.doc.to_string()
    }

    pub fn mark_saved(&mut self, path: Option<String>, title: Option<String>) {
        if let Some(p) = path {
            self.path = Some(p);
        }
        if let Some(t) = title {
            self.title = t;
        }
        self.saved_revision = self.history.current_revision();
    }

    pub fn apply_text_replace(&mut self, new_text: &str, cursor_after: usize, grouped: bool) {
        let tx = Transaction::from_full_replace(&self.doc, new_text);
        if tx.changes.is_empty() {
            return;
        }
        let before = self.doc.clone();
        let sel_before = self.selection.clone();
        tx.apply(&mut self.doc);
        // Grouped edits come from the keyboard/mouse; the rest are editor commands.
        let (cursor, source) = if grouped {
            (Some(cursor_after), EditSource::User)
        } else {
            (None, EditSource::Command)
        };
        self.recording.record(&before.to_string(), new_text, cursor, source);
        let mut sel_after = Selection::point(cursor_after);
        sel_after.clamp(self.doc.len_chars());
        if grouped {
            self.history.commit_grouped(
                tx,
                &before,
                sel_before,
                sel_after.clone(),
                Instant::now(),
                Duration::from_millis(500),
            );
        } else {
            self.history
                .commit(tx, &before, sel_before, sel_after.clone());
        }
        self.selection = sel_after;
    }

    pub fn undo(&mut self) -> Option<Selection> {
        let before = self.text();
        let sel = self.history.undo(&mut self.doc)?;
        self.recording.record(&before, &self.doc.to_string(), None, EditSource::Undo);
        self.selection = sel.clone();
        Some(sel)
    }

    pub fn redo(&mut self) -> Option<Selection> {
        let before = self.text();
        let sel = self.history.redo(&mut self.doc)?;
        self.recording.record(&before, &self.doc.to_string(), None, EditSource::Redo);
        self.selection = sel.clone();
        Some(sel)
    }
}

#[derive(Debug)]
pub struct TabManager {
    pub(crate) next_id: usize,
    pub tabs: Vec<EditorTab>,
    pub active_idx: usize,
}

impl Default for TabManager {
    fn default() -> Self {
        Self::with_initial("untitled.asm", "")
    }
}

impl TabManager {
    pub fn with_initial(title: &str, text: &str) -> Self {
        Self {
            next_id: 2,
            tabs: vec![EditorTab::new(1, title.to_string(), None, text)],
            active_idx: 0,
        }
    }

    pub fn active(&self) -> &EditorTab {
        &self.tabs[self.active_idx]
    }

    pub fn active_mut(&mut self) -> &mut EditorTab {
        &mut self.tabs[self.active_idx]
    }

    pub fn new_tab(&mut self, title: &str, path: Option<String>, text: &str) -> usize {
        let id = self.next_id;
        self.next_id += 1;
        self.tabs
            .push(EditorTab::new(id, title.to_string(), path, text));
        self.active_idx = self.tabs.len() - 1;
        id
    }

    pub fn open_or_focus(&mut self, path: &str, title: &str, text: &str) -> usize {
        if let Some(pos) = self
            .tabs
            .iter()
            .position(|t| t.path.as_deref() == Some(path))
        {
            self.active_idx = pos;
            return self.tabs[pos].id;
        }
        // Reuse initial untouched empty tab if only 1 tab exists
        if self.tabs.len() == 1
            && self.tabs[0].path.is_none()
            && !self.tabs[0].is_dirty()
            && self.tabs[0].doc.len_chars() == 0
        {
            self.tabs[0] = EditorTab::new(self.tabs[0].id, title.to_string(), Some(path.to_string()), text);
            self.active_idx = 0;
            return self.tabs[0].id;
        }
        self.new_tab(title, Some(path.to_string()), text)
    }

    pub fn close_tab(&mut self, idx: usize) -> bool {
        if self.tabs.len() <= 1 || idx >= self.tabs.len() {
            return false;
        }
        self.tabs.remove(idx);
        if self.active_idx >= self.tabs.len() {
            self.active_idx = self.tabs.len() - 1;
        }
        true
    }

    pub fn switch_next(&mut self) {
        if !self.tabs.is_empty() {
            self.active_idx = (self.active_idx + 1) % self.tabs.len();
        }
    }
}

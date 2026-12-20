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
    /// Pinned tabs stay at the left and survive "close others".
    pub pinned: bool,
    /// The last change was typed, so more typing may join its undo step.
    typing: bool,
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
            pinned: false,
            typing: false,
        }
    }

    pub fn is_dirty(&self) -> bool {
        self.history.current_revision() != self.saved_revision
    }

    /// Makes the tab count as changed, e.g. after its encoding or line end was switched.
    pub fn mark_dirty(&mut self) {
        self.saved_revision = usize::MAX;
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
        // Grouped edits come from the keyboard/mouse; the rest are editor commands.
        if grouped {
            self.replace(new_text, cursor_after, EditSource::User, Some(Duration::from_millis(500)));
        } else {
            self.replace(new_text, cursor_after, EditSource::Command, None);
        }
    }

    /// Like an editor command, but part of the undo step before it.
    pub fn amend_text_replace(&mut self, new_text: &str, cursor_after: usize) {
        self.replace(new_text, cursor_after, EditSource::Command, Some(Duration::MAX));
    }

    /// `group`: join the last undo step when it is at most this old.
    fn replace(&mut self, new_text: &str, cursor_after: usize, source: EditSource, group: Option<Duration>) {
        // A saved step stays as it was saved, or the tab would look saved with new text in it.
        let group = group
            .filter(|_| self.is_dirty())
            .filter(|_| source != EditSource::User || self.typing);
        let tx = Transaction::from_full_replace(&self.doc, new_text);
        if tx.changes.is_empty() {
            return;
        }
        let before = self.doc.clone();
        let sel_before = self.selection.clone();
        tx.apply(&mut self.doc);
        let cursor = (source == EditSource::User).then_some(cursor_after);
        self.recording.record(&before.to_string(), new_text, cursor, source);
        self.typing = source == EditSource::User;
        let mut sel_after = Selection::point(cursor_after);
        sel_after.clamp(self.doc.len_chars());
        if let Some(window) = group {
            self.history.commit_grouped(
                tx,
                &before,
                sel_before,
                sel_after.clone(),
                Instant::now(),
                window,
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
        self.typing = false;
        self.selection = sel.clone();
        Some(sel)
    }

    pub fn redo(&mut self) -> Option<Selection> {
        let before = self.text();
        let sel = self.history.redo(&mut self.doc)?;
        self.recording.record(&before, &self.doc.to_string(), None, EditSource::Redo);
        self.typing = false;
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

    /// Moves tab `idx` one place left (`-1`) or right (`1`) within its group (pinned tabs stay
    /// left of the others). Returns the new index.
    pub fn move_tab(&mut self, idx: usize, delta: isize) -> Option<usize> {
        let to = idx.checked_add_signed(delta).filter(|&t| t < self.tabs.len())?;
        if self.tabs[idx].pinned != self.tabs[to].pinned {
            return None;
        }
        let active_id = self.active().id;
        self.tabs.swap(idx, to);
        self.active_idx = self.tabs.iter().position(|t| t.id == active_id).unwrap_or(0);
        Some(to)
    }

    /// Pins or unpins tab `idx` and moves it to the edge of its new group.
    pub fn toggle_pin(&mut self, idx: usize) {
        if idx >= self.tabs.len() {
            return;
        }
        let active_id = self.active().id;
        let mut tab = self.tabs.remove(idx);
        tab.pinned = !tab.pinned;
        let pinned = self.tabs.iter().filter(|t| t.pinned).count();
        self.tabs.insert(pinned, tab);
        self.active_idx = self.tabs.iter().position(|t| t.id == active_id).unwrap_or(0);
    }

    /// Ids of the tabs "close others" would close: everything but `keep` and the pinned tabs.
    pub fn others_to_close(&self, keep: usize) -> Vec<usize> {
        let keep_id = self.tabs.get(keep).map(|t| t.id);
        self.tabs.iter().filter(|t| !t.pinned && Some(t.id) != keep_id).map(|t| t.id).collect()
    }

    /// Closes the tab with `id` (the last tab cannot be closed).
    pub fn close_by_id(&mut self, id: usize) -> bool {
        let Some(i) = self.tabs.iter().position(|t| t.id == id) else { return false };
        let active_id = self.active().id;
        if !self.close_tab(i) {
            return false;
        }
        self.active_idx = self.tabs.iter().position(|t| t.id == active_id).unwrap_or(self.active_idx.min(self.tabs.len() - 1));
        true
    }

    pub fn switch_next(&mut self) {
        if !self.tabs.is_empty() {
            self.active_idx = (self.active_idx + 1) % self.tabs.len();
        }
    }
}

#[cfg(test)]
mod order_tests {
    use super::*;

    fn mgr() -> TabManager {
        let mut m = TabManager::with_initial("a", "");
        for n in ["b", "c", "d"] {
            m.new_tab(n, None, "");
        }
        m
    }

    fn titles(m: &TabManager) -> String {
        m.tabs.iter().map(|t| t.title.as_str()).collect()
    }

    #[test]
    fn tabs_move_pin_and_close_others() {
        let mut m = mgr();
        m.active_idx = 3; // d
        assert_eq!(m.move_tab(3, -1), Some(2));
        assert_eq!(titles(&m), "abdc");
        assert_eq!(m.active().title, "d");
        assert_eq!(m.move_tab(0, -1), None);
        m.toggle_pin(3); // c
        assert_eq!(titles(&m), "cabd");
        assert_eq!(m.active().title, "d");
        assert_eq!(m.move_tab(1, -1), None, "cannot cross the pinned group");
        m.toggle_pin(0);
        assert_eq!(titles(&m), "cabd");
        let m2 = {
            let mut m = mgr();
            m.toggle_pin(2);
            m
        };
        let close = m2.others_to_close(1);
        assert_eq!(close.len(), 2, "keeps the pinned c and the chosen tab");
    }

    #[test]
    fn closing_by_id_keeps_the_active_tab() {
        let mut m = mgr();
        m.active_idx = 3;
        let first = m.tabs[0].id;
        assert!(m.close_by_id(first));
        assert_eq!(m.active().title, "d");
        let mut one = TabManager::with_initial("x", "");
        assert!(!one.close_by_id(one.tabs[0].id));
    }
}

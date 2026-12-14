use std::time::{Duration, Instant};

use ropey::Rope;

use crate::{Selection, Transaction};

#[derive(Debug, Clone)]
pub struct Revision {
    pub parent: usize,
    pub last_child: Option<usize>,
    pub transaction: Transaction,
    pub inversion: Transaction,
    pub selection_before: Selection,
    pub selection_after: Selection,
    pub timestamp: Instant,
}

#[derive(Debug, Clone)]
pub struct History {
    revisions: Vec<Revision>,
    current: usize,
}

impl Default for History {
    fn default() -> Self {
        let empty = Rope::new();
        let noop = Transaction::from_change(&empty, 0, 0, "");
        Self {
            revisions: vec![Revision {
                parent: 0,
                last_child: None,
                transaction: noop.clone(),
                inversion: noop,
                selection_before: Selection::default(),
                selection_after: Selection::default(),
                timestamp: Instant::now(),
            }],
            current: 0,
        }
    }
}

impl History {
    pub fn current_revision(&self) -> usize {
        self.current
    }

    pub fn can_undo(&self) -> bool {
        self.current != 0
    }

    pub fn can_redo(&self) -> bool {
        self.revisions
            .get(self.current)
            .and_then(|r| r.last_child)
            .is_some()
    }

    pub fn commit(
        &mut self,
        tx: Transaction,
        before: &Rope,
        selection_before: Selection,
        selection_after: Selection,
    ) {
        self.commit_at(tx, before, selection_before, selection_after, Instant::now());
    }

    pub fn commit_at(
        &mut self,
        tx: Transaction,
        before: &Rope,
        selection_before: Selection,
        selection_after: Selection,
        now: Instant,
    ) {
        if tx.changes.is_empty() {
            return;
        }
        let inversion = tx.invert(before);
        let new_idx = self.revisions.len();
        let parent = self.current;
        self.revisions[parent].last_child = Some(new_idx);
        self.revisions.push(Revision {
            parent,
            last_child: None,
            transaction: tx,
            inversion,
            selection_before,
            selection_after,
            timestamp: now,
        });
        self.current = new_idx;
    }

    /// Commits a change, merging with the current revision if within `group_window` (e.g. 500ms)
    /// and the current revision is a leaf.
    pub fn commit_grouped(
        &mut self,
        tx: Transaction,
        before: &Rope,
        selection_before: Selection,
        selection_after: Selection,
        now: Instant,
        group_window: Duration,
    ) {
        if tx.changes.is_empty() {
            return;
        }
        if self.current != 0 {
            let cur = &self.revisions[self.current];
            if cur.last_child.is_none()
                && now.saturating_duration_since(cur.timestamp) <= group_window
                && cur.transaction.changes.len_after == tx.changes.len
            {
                // Reconstruct state before `cur` by applying `cur.inversion` to `before`
                let mut root_before = before.clone();
                cur.inversion.apply(&mut root_before);
                let mut after_both = before.clone();
                tx.apply(&mut after_both);
                let merged_tx = Transaction::from_full_replace(&root_before, &after_both.to_string());
                if merged_tx.changes.is_empty() {
                    let parent = cur.parent;
                    self.current = parent;
                    self.revisions[parent].last_child = None;
                    return;
                }
                let merged_inv = merged_tx.invert(&root_before);
                let sel_before = cur.selection_before.clone();
                let cur_mut = &mut self.revisions[self.current];
                cur_mut.transaction = merged_tx;
                cur_mut.inversion = merged_inv;
                cur_mut.selection_before = sel_before;
                cur_mut.selection_after = selection_after;
                cur_mut.timestamp = now;
                return;
            }
        }
        self.commit_at(tx, before, selection_before, selection_after, now);
    }

    pub fn undo(&mut self, doc: &mut Rope) -> Option<Selection> {
        if self.current == 0 {
            return None;
        }
        let rev = &self.revisions[self.current];
        rev.inversion.apply(doc);
        let sel = rev.selection_before.clone();
        self.current = rev.parent;
        Some(sel)
    }

    pub fn redo(&mut self, doc: &mut Rope) -> Option<Selection> {
        let next_idx = self.revisions.get(self.current)?.last_child?;
        let rev = &self.revisions[next_idx];
        rev.transaction.apply(doc);
        let sel = rev.selection_after.clone();
        self.current = next_idx;
        Some(sel)
    }
}

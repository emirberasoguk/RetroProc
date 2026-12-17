//! Time-stamped record of every edit made in a tab: replay, paste detection, JSON export.
//!
//! Unlike `History`, nothing is merged or dropped here: undo is recorded as one more edit.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ropey::Rope;
use serde::{Deserialize, Serialize};

/// A single insertion this long, arriving without a paste signal, was not typed.
const LIKELY_PASTE_CHARS: usize = 20;
/// Keystrokes closer than this for `BURST_CHARS` in a row are not human typing. The run is long
/// enough that a short UI stall, which squeezes queued keys together, does not trigger it.
const BURST_GAP_MS: u64 = 30;
const BURST_CHARS: usize = 40;
/// A recording keeps at most this many events; older ones are folded into `initial`.
pub const MAX_EVENTS: usize = 20_000;
/// ... and at most this many bytes of inserted text in its events.
pub const MAX_INSERTED_BYTES: usize = 4 * 1024 * 1024;
/// Stored recordings and session files larger than this are refused before they are read.
pub const MAX_FILE_BYTES: u64 = 16 * 1024 * 1024;
/// Pauses are shortened to this during playback.
const MAX_PLAYBACK_GAP_MS: u64 = 2_000;

/// What the editor knows for certain about an edit when it happens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EditSource {
    User,
    Paste,
    Completion,
    Command,
    Undo,
    Redo,
}

/// How an edit is presented, after looking at its size, speed and origin.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EditKind {
    Typed,
    Deleted,
    Pasted,
    /// Text that already existed in this tab: code being moved or copied around.
    OwnPaste,
    LikelyPasted,
    Completion,
    Command,
    Undo,
    Redo,
}

/// Where a character of the current text came from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Initial,
    Typed,
    Pasted,
    LikelyPasted,
    Tool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EditEvent {
    pub t_ms: u64,
    pub source: EditSource,
    /// Character offset of the edit.
    pub pos: usize,
    pub removed: String,
    pub inserted: String,
}

#[derive(Debug, Clone)]
pub struct Recording {
    pub started_unix_ms: u64,
    pub initial: String,
    pub events: Vec<EditEvent>,
    clock: Instant,
    action_start: usize,
    relabels: usize,
    inserted_bytes: usize,
}

impl Recording {
    pub fn new(initial: &str) -> Self {
        Self {
            started_unix_ms: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as u64),
            initial: initial.to_string(),
            events: Vec::new(),
            clock: Instant::now(),
            action_start: 0,
            relabels: 0,
            inserted_bytes: 0,
        }
    }

    /// Folds the oldest events into `initial` once a cap is exceeded (down to 3/4 of it, so the
    /// O(n) fold is not repeated on every keystroke). Replay of the rest still ends at the current text.
    fn enforce_limits(&mut self) {
        if self.events.len() <= MAX_EVENTS && self.inserted_bytes <= MAX_INSERTED_BYTES {
            return;
        }
        let (mut n, mut bytes, mut k) = (self.events.len(), self.inserted_bytes, 0);
        while k < self.events.len() && (n > MAX_EVENTS * 3 / 4 || bytes > MAX_INSERTED_BYTES * 3 / 4) {
            bytes -= self.events[k].inserted.len();
            n -= 1;
            k += 1;
        }
        self.initial = self.text_at(k);
        self.events.drain(..k);
        self.action_start = self.action_start.saturating_sub(k);
        self.inserted_bytes = bytes;
    }

    /// `cursor` is the caret after the edit. It settles which of several equal diffs really
    /// happened, e.g. which of two identical lines was the inserted one.
    pub fn record(&mut self, before: &str, after: &str, cursor: Option<usize>, source: EditSource) {
        self.record_at(self.clock.elapsed().as_millis() as u64, before, after, cursor, source);
    }

    pub fn record_at(
        &mut self,
        t_ms: u64,
        before: &str,
        after: &str,
        cursor: Option<usize>,
        source: EditSource,
    ) {
        let old: Vec<char> = before.chars().collect();
        let new: Vec<char> = after.chars().collect();
        let max_suffix = cursor.map_or(new.len(), |c| new.len().saturating_sub(c));
        let suffix = old
            .iter()
            .rev()
            .zip(new.iter().rev())
            .take(max_suffix)
            .take_while(|(a, b)| a == b)
            .count();
        let (old, new) = (&old[..old.len() - suffix], &new[..new.len() - suffix]);
        let pos = old.iter().zip(new).take_while(|(a, b)| a == b).count();
        if pos == old.len() && pos == new.len() {
            return;
        }
        let inserted: String = new[pos..].iter().collect();
        self.inserted_bytes += inserted.len();
        self.events.push(EditEvent { t_ms, source, pos, removed: old[pos..].iter().collect(), inserted });
        self.enforce_limits();
    }

    /// Marks the start of one user action (a keystroke, a paste, a drop).
    pub fn begin_action(&mut self) {
        self.action_start = self.events.len();
    }

    /// Folds everything since `begin_action` into one edit made by `source`. GTK reports a paste
    /// only after inserting it, possibly in several pieces.
    pub fn relabel_action(&mut self, source: EditSource) {
        let start = self.action_start.min(self.events.len());
        let Some(last) = self.events.last().filter(|_| start < self.events.len()) else {
            return;
        };
        let t_ms = last.t_ms;
        let cursor = last.pos + last.inserted.chars().count();
        let (before, after) = (self.text_at(start), self.text_at(self.events.len()));
        self.events.truncate(start);
        self.inserted_bytes = self.events.iter().map(|e| e.inserted.len()).sum();
        self.record_at(t_ms, &before, &after, Some(cursor), source);
        self.action_start = self.events.len();
        self.relabels += 1;
    }

    /// Text after the first `n` events.
    pub fn text_at(&self, n: usize) -> String {
        let mut doc = Rope::from_str(&self.initial);
        for ev in &self.events[..n] {
            doc.remove(ev.pos..ev.pos + ev.removed.chars().count());
            doc.insert(ev.pos, &ev.inserted);
        }
        doc.to_string()
    }

    /// Playback time of each event, with long pauses shortened.
    pub fn playback_times(&self) -> Vec<u64> {
        let (mut prev, mut total) = (0, 0);
        self.events
            .iter()
            .map(|ev| {
                total += ev.t_ms.saturating_sub(prev).min(MAX_PLAYBACK_GAP_MS);
                prev = ev.t_ms;
                total
            })
            .collect()
    }

    /// Flags user edits that were probably pasted although no paste was reported.
    fn likely_pasted(&self) -> Vec<bool> {
        let mut flags: Vec<bool> = self
            .events
            .iter()
            .map(|ev| {
                let has_text = ev.inserted.chars().any(|c| !c.is_whitespace());
                ev.source == EditSource::User
                    && has_text
                    && (ev.inserted.chars().count() >= LIKELY_PASTE_CHARS
                        || ev.inserted.contains('\n'))
            })
            .collect();

        let is_key = |ev: &EditEvent| {
            ev.source == EditSource::User && ev.removed.is_empty() && !ev.inserted.is_empty()
        };
        let mut start = 0;
        while start < self.events.len() {
            let mut end = start + 1;
            if is_key(&self.events[start]) {
                while end < self.events.len()
                    && is_key(&self.events[end])
                    && self.events[end].t_ms.saturating_sub(self.events[end - 1].t_ms) < BURST_GAP_MS
                {
                    end += 1;
                }
                let text: String = self.events[start..end].iter().map(|e| e.inserted.as_str()).collect();
                // A held-down key repeats one character just as fast.
                let held_key = text.chars().all(|c| text.starts_with(c));
                if text.chars().count() >= BURST_CHARS && !held_key {
                    flags[start..end].fill(true);
                }
            }
            start = end;
        }
        flags
    }

    /// `(origin, character count)` for the current text, ignoring whitespace.
    pub fn origin_counts(replay: &Replay) -> [(Origin, usize); 5] {
        [Origin::Typed, Origin::Pasted, Origin::LikelyPasted, Origin::Tool, Origin::Initial].map(|o| {
            let n = replay
                .chars
                .iter()
                .zip(&replay.origins)
                .filter(|(c, origin)| **origin == o && !c.is_whitespace())
                .count();
            (o, n)
        })
    }

    pub fn to_json(&self, title: &str) -> String {
        serde_json::to_string_pretty(&self.to_value(title)).unwrap_or_default()
    }

    /// Reads back what `to_json` wrote. Returns the stored title and the recording.
    pub fn from_json(json: &str) -> Result<(String, Self), String> {
        if json.len() as u64 > MAX_FILE_BYTES {
            return Err("code history file is too large".into());
        }
        let v: serde_json::Value = serde_json::from_str(json).map_err(|e| e.to_string())?;
        Self::from_value(&v)
    }

    pub fn from_value(v: &serde_json::Value) -> Result<(String, Self), String> {
        #[derive(Deserialize)]
        struct Ev {
            t_ms: u64,
            kind: EditKind,
            pos: usize,
            removed: String,
            inserted: String,
        }
        #[derive(Deserialize)]
        struct Doc {
            format: String,
            #[serde(default)]
            title: String,
            #[serde(default)]
            started_unix_ms: u64,
            initial_text: String,
            events: Vec<Ev>,
        }
        let doc = Doc::deserialize(v).map_err(|e| e.to_string())?;
        let bytes: usize = doc.events.iter().map(|e| e.inserted.len()).sum();
        if doc.events.len() > MAX_EVENTS || bytes > MAX_INSERTED_BYTES {
            return Err("code history has too many events".into());
        }
        if doc.format != "emu8086-code-history" {
            return Err("not an emu8086 code history file".into());
        }
        // Check every event against the text so a hand-edited file cannot panic the replay.
        let mut text: Vec<char> = doc.initial_text.chars().collect();
        let mut events = Vec::with_capacity(doc.events.len());
        for (i, ev) in doc.events.into_iter().enumerate() {
            let removed: Vec<char> = ev.removed.chars().collect();
            let end = ev.pos + removed.len();
            if end > text.len() || text[ev.pos..end] != removed[..] {
                return Err(format!("event {} does not match the text", i + 1));
            }
            text.splice(ev.pos..end, ev.inserted.chars());
            // The kind is re-derived on replay; only the editor's own signal is kept.
            let source = match ev.kind {
                EditKind::Typed | EditKind::Deleted | EditKind::LikelyPasted => EditSource::User,
                EditKind::Pasted | EditKind::OwnPaste => EditSource::Paste,
                EditKind::Completion => EditSource::Completion,
                EditKind::Command => EditSource::Command,
                EditKind::Undo => EditSource::Undo,
                EditKind::Redo => EditSource::Redo,
            };
            events.push(EditEvent { t_ms: ev.t_ms, source, pos: ev.pos, removed: ev.removed, inserted: ev.inserted });
        }
        // New edits continue after the last stored one instead of starting again at 0.
        let last_ms = events.last().map_or(0, |e| e.t_ms);
        let clock = Instant::now()
            .checked_sub(Duration::from_millis(last_ms + 1_000))
            .unwrap_or_else(Instant::now);
        let n = events.len();
        Ok((
            doc.title,
            Self {
                started_unix_ms: doc.started_unix_ms,
                initial: doc.initial_text,
                events,
                clock,
                action_start: n,
                relabels: 0,
                inserted_bytes: bytes,
            },
        ))
    }

    pub fn to_value(&self, title: &str) -> serde_json::Value {
        let mut replay = Replay::default();
        replay.seek(self, self.events.len());
        let events: Vec<_> = self
            .events
            .iter()
            .zip(&replay.kinds)
            .map(|(ev, kind)| {
                serde_json::json!({
                    "t_ms": ev.t_ms,
                    "kind": kind,
                    "pos": ev.pos,
                    "removed": ev.removed,
                    "inserted": ev.inserted,
                })
            })
            .collect();
        let [typed, pasted, likely, tool, initial] = Self::origin_counts(&replay).map(|(_, n)| n);
        serde_json::json!({
            "format": "emu8086-code-history",
            "version": 1,
            "title": title,
            "started_unix_ms": self.started_unix_ms,
            "initial_text": self.initial,
            "events": events,
            "final_text": replay.text(),
            "final_chars_by_origin": {
                "typed": typed,
                "pasted": pasted,
                "likely_pasted": likely,
                "editor_command": tool,
                "initial": initial,
            },
        })
    }
}

#[derive(Debug, Clone)]
struct Removed {
    pos: usize,
    event: usize,
    chars: Vec<char>,
    origins: Vec<Origin>,
}

/// The text of a `Recording` at some event, with the origin of every character.
#[derive(Debug, Clone, Default)]
pub struct Replay {
    pub chars: Vec<char>,
    pub origins: Vec<Origin>,
    /// Kind of each event applied so far.
    pub kinds: Vec<EditKind>,
    likely: Vec<bool>,
    removed: Vec<Removed>,
    key: Option<(u64, usize)>,
}

impl Replay {
    pub fn text(&self) -> String {
        self.chars.iter().collect()
    }

    /// Moves to the state after the first `n` events. Forward steps are incremental; going back,
    /// or a changed verdict on an event already applied, starts over.
    pub fn seek(&mut self, rec: &Recording, n: usize) {
        let n = n.min(rec.events.len());
        let likely = rec.likely_pasted();
        let key = Some((rec.started_unix_ms, rec.relabels));
        let done = self.kinds.len();
        if self.key != key || done > n || self.likely.get(..done) != likely.get(..done) {
            *self = Self {
                chars: rec.initial.chars().collect(),
                origins: vec![Origin::Initial; rec.initial.chars().count()],
                key,
                ..Self::default()
            };
        }
        self.likely = likely;
        for i in self.kinds.len()..n {
            self.step(i, &rec.events[i]);
        }
    }

    fn step(&mut self, i: usize, ev: &EditEvent) {
        let end = ev.pos + ev.removed.chars().count();
        let gone = Removed {
            pos: ev.pos,
            event: i,
            chars: self.chars.drain(ev.pos..end).collect(),
            origins: self.origins.drain(ev.pos..end).collect(),
        };
        let text: Vec<char> = ev.inserted.chars().collect();
        let known = match ev.source {
            EditSource::Undo | EditSource::Redo | EditSource::Command => self.command_origins(&gone, &text),
            EditSource::Paste => self.find(&gone, &text),
            EditSource::User if text.len() > 1 => self.find(&gone, &text),
            EditSource::User | EditSource::Completion => None,
        };
        let likely = self.likely[i];
        let kind = match ev.source {
            EditSource::User if text.is_empty() => EditKind::Deleted,
            EditSource::User if likely && known.is_some() => EditKind::OwnPaste,
            EditSource::User if likely => EditKind::LikelyPasted,
            EditSource::User => EditKind::Typed,
            EditSource::Paste if known.is_some() => EditKind::OwnPaste,
            EditSource::Paste => EditKind::Pasted,
            EditSource::Completion => EditKind::Completion,
            EditSource::Command => EditKind::Command,
            EditSource::Undo => EditKind::Undo,
            EditSource::Redo => EditKind::Redo,
        };
        let fallback = match kind {
            EditKind::Typed | EditKind::Deleted => Origin::Typed,
            EditKind::Pasted => Origin::Pasted,
            EditKind::LikelyPasted => Origin::LikelyPasted,
            _ => Origin::Tool,
        };
        let origins = match (kind, known) {
            (EditKind::Typed, _) | (_, None) => vec![fallback; text.len()],
            (_, Some(known)) => known,
        };
        self.chars.splice(ev.pos..ev.pos, text);
        self.origins.splice(ev.pos..ev.pos, origins);
        self.kinds.push(kind);
        self.remember(gone);
    }

    /// Keeps removed text so undo or cut-and-paste gives characters back their old origin.
    /// Consecutive Backspace/Delete presses are joined, because undo restores them in one go.
    fn remember(&mut self, gone: Removed) {
        if gone.chars.is_empty() {
            return;
        }
        if let Some(last) = self.removed.last_mut().filter(|l| l.event + 1 == gone.event) {
            let at = if gone.pos + gone.chars.len() == last.pos {
                Some(0)
            } else if gone.pos == last.pos {
                Some(last.chars.len())
            } else {
                None
            };
            if let Some(at) = at {
                last.pos = gone.pos;
                last.event = gone.event;
                last.chars.splice(at..at, gone.chars);
                last.origins.splice(at..at, gone.origins);
                return;
            }
        }
        self.removed.push(gone);
    }

    /// Looks for `text` in what this edit replaced, in earlier deletions, then in the document.
    fn find(&self, gone: &Removed, text: &[char]) -> Option<Vec<Origin>> {
        if text.iter().all(|c| c.is_whitespace()) {
            return None;
        }
        std::iter::once((&gone.chars, &gone.origins))
            .chain(self.removed.iter().rev().map(|r| (&r.chars, &r.origins)))
            .chain(std::iter::once((&self.chars, &self.origins)))
            .find_map(|(chars, origins)| {
                let at = chars.windows(text.len()).position(|w| w == text)?;
                Some(origins[at..at + text.len()].to_vec())
            })
    }

    /// Editor commands rewrite lines (comment, rename, move). Each new line keeps the origin of
    /// the line it came from, so a command cannot turn pasted code into something else.
    fn command_origins(&self, gone: &Removed, text: &[char]) -> Option<Vec<Origin>> {
        if let Some(found) = self.find(gone, text) {
            return Some(found);
        }
        let old_lines: Vec<(&[char], Origin)> = {
            let mut at = 0;
            gone.chars
                .split_inclusive(|c| *c == '\n')
                .map(|line| {
                    let first = line.iter().position(|c| !c.is_whitespace()).unwrap_or(0);
                    let origin = gone.origins[at + first];
                    at += line.len();
                    (line, origin)
                })
                .collect()
        };
        let new_lines: Vec<&[char]> = text.split_inclusive(|c| *c == '\n').collect();
        // Compared by line ends: a diff may stop in the middle of a line.
        let newlines = |chars: &[char]| chars.iter().filter(|c| **c == '\n').count();
        let same_count = newlines(&gone.chars) == newlines(text);
        let mut origins = Vec::with_capacity(text.len());
        for (i, line) in new_lines.iter().enumerate() {
            let moved = old_lines.iter().find(|(old, _)| old == line).map(|(_, o)| *o);
            let origin = moved
                .or_else(|| old_lines.get(i).filter(|_| same_count).map(|(_, o)| *o))
                .unwrap_or(Origin::Tool);
            origins.extend(std::iter::repeat_n(origin, line.len()));
        }
        Some(origins)
    }
}

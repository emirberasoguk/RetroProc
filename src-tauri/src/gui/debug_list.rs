//! The breakpoint list of the editor, without GTK: one list per file, by line, that follows the
//! edits, and the link between the lines in the editor and the loaded program.

use crate::cpu::breakpoints::BreakpointRule;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet};

/// Key of the breakpoints on addresses without a source line; `line` is the physical address.
pub const ADDRESSES: &str = "@";
const UNTITLED: &str = "untitled:";

fn yes() -> bool {
    true
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Bp {
    /// Counted from 1.
    pub line: usize,
    #[serde(flatten)]
    pub rule: BreakpointRule,
    #[serde(default = "yes")]
    pub enabled: bool,
}

impl Bp {
    pub fn at(line: usize) -> Self {
        Bp { line, enabled: true, ..Default::default() }
    }

    /// `AX == 4, hits >=3, log: ax={AX}`; the words are translated by the caller.
    pub fn summary(&self, hits: &str, log: &str) -> String {
        let r = &self.rule;
        let parts = [(r.condition.trim(), ""), (r.hits.trim(), hits), (r.log.as_str(), log)];
        let parts = parts.iter().filter(|(v, _)| !v.is_empty());
        parts.map(|(v, name)| format!("{name}{v}")).collect::<Vec<_>>().join(", ")
    }
}

/// Where the lines of a text went in an edited version of it.
pub struct LineMap {
    /// Lines before the edit.
    head: usize,
    /// New place of the lines in the edited part.
    mid: Vec<Option<usize>>,
    /// How far the lines after it moved.
    shift: isize,
}

impl LineMap {
    pub fn new(old: &str, new: &str) -> Self {
        let old: Vec<&str> = old.split('\n').collect();
        let new: Vec<&str> = new.split('\n').collect();
        let head = old.iter().zip(&new).take_while(|(a, b)| a == b).count();
        let tail = old[head..].iter().rev().zip(new[head..].iter().rev()).take_while(|(a, b)| a == b).count();
        let (cut, put) = (&old[head..old.len() - tail], &new[head..new.len() - tail]);

        // A moved or re-indented line is found by its text; equal lines keep their order.
        // The formatter changes spaces and case, and puts `start: mov ax, 5` on two lines.
        let key = |s: &str| {
            let text: String = s.split_whitespace().collect::<String>().to_lowercase();
            match text.split_once(':') {
                Some((label, rest)) if !rest.is_empty() && label.chars().all(crate::asm_scan::is_ident) => rest.into(),
                _ => text,
            }
        };
        let mut places: HashMap<String, Vec<usize>> = HashMap::new();
        for (i, line) in put.iter().enumerate().rev() {
            places.entry(key(line)).or_default().push(i);
        }
        let find = |line: &&str| {
            let text = key(line);
            if text.is_empty() { None } else { places.get_mut(&text).and_then(Vec::pop) }
        };
        let found: Vec<Option<usize>> = cut.iter().map(find).collect();
        let taken: HashSet<usize> = found.iter().flatten().copied().collect();
        let guess = |i: usize| {
            let at = if cut.len() == put.len() || i == 0 {
                i
            } else if i + 1 == cut.len() {
                // Joined with the line above.
                put.len().checked_sub(1)?
            } else {
                return None;
            };
            (at < put.len() && !taken.contains(&at)).then_some(at)
        };
        let mid = found.iter().enumerate().map(|(i, f)| f.or_else(|| guess(i)).map(|at| head + at + 1)).collect();
        LineMap {
            head,
            mid,
            shift: new.len() as isize - old.len() as isize,
        }
    }

    /// The new number of a line, or `None` when it was deleted.
    pub fn get(&self, line: usize) -> Option<usize> {
        match line.checked_sub(self.head + 1) {
            None => Some(line),
            Some(i) if i < self.mid.len() => self.mid[i],
            Some(_) => line.checked_add_signed(self.shift),
        }
    }
}

/// The program in the CPU that was compiled from a tab.
#[derive(Debug, Default)]
pub struct Program {
    pub key: String,
    /// Compiled line -> address of its first instruction.
    pub lines: BTreeMap<usize, usize>,
    /// Compiled line -> its line in the editor now; index 0 is line 1.
    now: Vec<Option<usize>>,
}

impl Program {
    pub fn new(key: String, lines: BTreeMap<usize, usize>, line_count: usize) -> Self {
        Program { key, lines, now: (1..=line_count).map(Some).collect() }
    }

    fn editor_line(&self, compiled: usize) -> Option<usize> {
        self.now.get(compiled.checked_sub(1)?).copied().flatten()
    }

    pub fn follow_edit(&mut self, map: &LineMap) {
        for line in &mut self.now {
            *line = line.and_then(|l| map.get(l));
        }
    }

    /// Where a breakpoint on this editor line stops: the first instruction on or after it.
    pub fn address(&self, line: usize) -> Option<usize> {
        let places = self.lines.iter().filter_map(|(&c, &addr)| Some((self.editor_line(c)?, addr)));
        places.filter(|&(l, _)| l >= line).min().map(|(_, addr)| addr)
    }

    /// The editor line whose code starts at this address.
    pub fn line_at(&self, addr: usize) -> Option<usize> {
        let compiled = self.lines.iter().find(|(_, &a)| a == addr)?.0;
        self.editor_line(*compiled)
    }
}

#[derive(Debug, Default)]
pub struct Breakpoints {
    /// File path, `untitled:<title>` or `ADDRESSES` -> its breakpoints, sorted by line.
    pub files: BTreeMap<String, Vec<Bp>>,
    /// Tab id -> the key it had.
    tabs: HashMap<usize, String>,
}

impl Breakpoints {
    pub fn list(&self, key: &str) -> &[Bp] {
        self.files.get(key).map_or(&[], Vec::as_slice)
    }

    pub fn get(&self, key: &str, line: usize) -> Option<&Bp> {
        self.list(key).iter().find(|b| b.line == line)
    }

    /// Adds a breakpoint, or replaces the one on its line.
    pub fn set(&mut self, key: &str, bp: Bp) {
        let list = self.files.entry(key.to_string()).or_default();
        list.retain(|b| b.line != bp.line);
        list.push(bp);
        list.sort_by_key(|b| b.line);
    }

    pub fn remove(&mut self, key: &str, line: usize) -> Option<Bp> {
        let list = self.files.get_mut(key)?;
        let bp = list.remove(list.iter().position(|b| b.line == line)?);
        if list.is_empty() {
            self.files.remove(key);
        }
        Some(bp)
    }

    pub fn toggle(&mut self, key: &str, line: usize) {
        if self.remove(key, line).is_none() {
            self.set(key, Bp::at(line));
        }
    }

    pub fn follow_edit(&mut self, key: &str, map: &LineMap) {
        let Some(list) = self.files.remove(key) else { return };
        for mut bp in list {
            if let Some(line) = map.get(bp.line) {
                bp.line = line;
                if self.get(key, line).is_none() {
                    self.set(key, bp);
                }
            }
        }
    }

    /// Address and rule of everything that can stop this program.
    pub fn in_program(&self, program: Option<&Program>) -> BTreeMap<usize, BreakpointRule> {
        let active = |key: &str| self.list(key).iter().filter(|b| b.enabled).cloned().collect::<Vec<_>>();
        let mut out: BTreeMap<usize, BreakpointRule> =
            active(ADDRESSES).into_iter().map(|b| (b.line, b.rule)).collect();
        if let Some(p) = program {
            out.extend(active(&p.key).into_iter().filter_map(|b| Some((p.address(b.line)?, b.rule))));
        }
        out
    }

    /// Follows tabs that were renamed, saved under another name or closed.
    /// `tabs` holds `(id, path, title)`; returns `(old key, new key)` of the renamed ones.
    pub fn sync_tabs(&mut self, tabs: &[(usize, Option<&str>, &str)]) -> Vec<(String, String)> {
        let mut now: HashMap<usize, String> = HashMap::new();
        for (i, (id, path, title)) in tabs.iter().enumerate() {
            let twins = tabs[..i].iter().filter(|(_, p, t)| p.is_none() && t == title).count();
            let key = match path {
                Some(p) => p.to_string(),
                None if twins == 0 => format!("{UNTITLED}{title}"),
                None => format!("{UNTITLED}{title}#{}", twins + 1),
            };
            now.insert(*id, key);
        }
        if now == self.tabs {
            return Vec::new();
        }
        let mut renamed = Vec::new();
        let mut moved = Vec::new();
        for (id, old) in std::mem::take(&mut self.tabs) {
            let new = now.get(&id);
            if new == Some(&old) {
                continue;
            }
            // The file under the old name still exists and keeps its breakpoints.
            let list = if old.starts_with(UNTITLED) { self.files.remove(&old) } else { self.files.get(&old).cloned() };
            if let Some(new) = new {
                moved.extend(list.map(|l| (new.clone(), l)));
                renamed.push((old, new.clone()));
            }
        }
        self.files.extend(moved);
        self.tabs = now;
        renamed
    }

    pub fn tab_key(&self, id: usize) -> &str {
        self.tabs.get(&id).map_or("", String::as_str)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn moved(old: &str, new: &str) -> Vec<Option<usize>> {
        let map = LineMap::new(old, new);
        (1..=old.split('\n').count()).map(|l| map.get(l)).collect()
    }

    #[test]
    fn lines_follow_edits() {
        let s = Some;
        // The formatter, and Undo after it.
        let (messy, tidy) = ("\na: MOV ax,[ bx ]\nret\nb proc", "a:\n    mov     ax, [bx]\n    ret\n\nb proc");
        assert_eq!(moved(messy, tidy)[1..], [s(2), s(3), s(5)]);
        assert_eq!(moved(tidy, messy)[1..3], [s(2), s(3)]);
        // Enter at the start, in the middle and at the end of line 2.
        assert_eq!(moved("a\nmov ax\nc", "a\n\nmov ax\nc"), [s(1), s(3), s(4)]);
        assert_eq!(moved("a\nmov ax\nc", "a\nmov\n ax\nc"), [s(1), s(2), s(4)]);
        assert_eq!(moved("a\nmov ax\nc", "a\nmov ax\n\nc"), [s(1), s(2), s(4)]);
        // Typing in a line, deleting it, joining it with the one above.
        assert_eq!(moved("a\nb\nc", "a\nbb\nc"), [s(1), s(2), s(3)]);
        assert_eq!(moved("a\nb\nc", "a\nc"), [s(1), None, s(2)]);
        assert_eq!(moved("a\nb\nc", "ab\nc"), [s(1), s(1), s(2)]);
        // Moving a line up, re-indenting, changing case.
        assert_eq!(moved("a\nb\nc", "b\na\nc"), [s(2), s(1), s(3)]);
        assert_eq!(moved("a\nMOV  AX\nc", " a\n  mov ax\n c"), [s(1), s(2), s(3)]);
        // Deleting a block and writing something else there.
        assert_eq!(moved("a\nb\nc\nd\ne", "a\nx\ne"), [s(1), s(2), None, s(2), s(3)]);
        assert_eq!(moved("a", "a"), [s(1)]);
        assert_eq!(moved("a\nb", ""), [s(1), s(1)]);
    }

    #[test]
    fn breakpoints_follow_edits_and_merge() {
        let mut b = Breakpoints::default();
        b.set("f", Bp { rule: BreakpointRule { condition: "AX == 1".into(), ..Default::default() }, ..Bp::at(2) });
        b.toggle("f", 1);
        b.toggle("f", 3);
        b.follow_edit("f", &LineMap::new("a\nb\nc", "x\na\nc"));
        assert_eq!(b.list("f").iter().map(|x| x.line).collect::<Vec<_>>(), [2, 3]);
        b.toggle("f", 2);
        b.toggle("f", 3);
        assert!(b.files.is_empty());
    }

    #[test]
    fn program_lines_follow_the_editor() {
        let lines = BTreeMap::from([(2, 0x7100), (4, 0x7103), (5, 0x7105)]);
        let mut p = Program::new("f".into(), lines, 5);
        assert_eq!((p.address(1), p.address(3), p.address(6)), (Some(0x7100), Some(0x7103), None));
        assert_eq!((p.line_at(0x7103), p.line_at(0x7104)), (Some(4), None));
        p.follow_edit(&LineMap::new("1\n2\n3\n4\n5", "new\n1\n2\n3\n5"));
        assert_eq!((p.line_at(0x7100), p.line_at(0x7103), p.line_at(0x7105)), (Some(3), None, Some(5)));
        assert_eq!(p.address(4), Some(0x7105));

        let mut b = Breakpoints::default();
        b.toggle("f", 4);
        b.toggle("other", 1);
        b.toggle(ADDRESSES, 0x7200);
        b.set("f", Bp { enabled: false, ..Bp::at(2) });
        assert_eq!(b.in_program(Some(&p)).into_keys().collect::<Vec<_>>(), [0x7105, 0x7200]);
        assert_eq!(b.in_program(None).into_keys().collect::<Vec<_>>(), [0x7200]);
    }

    #[test]
    fn tabs_keep_their_breakpoints_when_renamed() {
        let mut b = Breakpoints::default();
        b.sync_tabs(&[(1, None, "a.asm"), (2, None, "a.asm"), (3, Some("/x.asm"), "x.asm")]);
        assert_eq!((b.tab_key(1), b.tab_key(2), b.tab_key(3)), ("untitled:a.asm", "untitled:a.asm#2", "/x.asm"));
        b.toggle("untitled:a.asm", 1);
        b.toggle("untitled:a.asm#2", 2);
        b.toggle("/x.asm", 3);
        // Tab 1 is closed, so tab 2 takes its name; tab 3 is saved under another one.
        let renamed = b.sync_tabs(&[(2, None, "a.asm"), (3, Some("/y.asm"), "y.asm")]);
        assert_eq!(renamed.len(), 2);
        assert_eq!(b.list("untitled:a.asm"), [Bp::at(2)]);
        assert_eq!((b.list("/x.asm"), b.list("/y.asm")), (&[Bp::at(3)][..], &[Bp::at(3)][..]));
        assert_eq!(b.files.len(), 3);
    }

    #[test]
    fn saved_form_is_small_and_tolerant() {
        let bp: Bp = serde_json::from_str(r#"{"line":7}"#).unwrap();
        assert_eq!(bp, Bp::at(7));
        let bp = Bp { rule: BreakpointRule { condition: "CX==0".into(), hits: "3".into(), log: String::new() }, ..Bp::at(2) };
        let back: Bp = serde_json::from_str(&serde_json::to_string(&bp).unwrap()).unwrap();
        assert_eq!(back, bp);
        assert_eq!(bp.summary("hits ", "log: "), "CX==0, hits 3");
    }
}

//! Places in files: following them through edits, the back/forward history and fuzzy matching.

/// Lines replaced by an edit: `removed` lines from `at` on became `added` lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LineEdit {
    pub at: usize,
    pub removed: usize,
    pub added: usize,
}

impl LineEdit {
    pub fn between(old: &str, new: &str) -> Option<Self> {
        if old == new {
            return None;
        }
        let a: Vec<&str> = old.split('\n').collect();
        let b: Vec<&str> = new.split('\n').collect();
        let at = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let max = a.len().min(b.len()) - at;
        let tail = a.iter().rev().zip(b.iter().rev()).take(max).take_while(|(x, y)| x == y).count();
        Some(Self { at, removed: a.len() - at - tail, added: b.len() - at - tail })
    }

    /// New number of a line; `None` when the line was deleted.
    pub fn map(&self, line: usize) -> Option<usize> {
        if line < self.at {
            Some(line)
        } else if line >= self.at + self.removed {
            Some(line - self.removed + self.added)
        } else if self.added > 0 {
            Some(self.at + (line - self.at).min(self.added - 1))
        } else {
            None
        }
    }

    /// Whether a line of `from..=to` (old numbers) changed, or lines were put between them.
    pub fn touches(&self, from: usize, to: usize) -> bool {
        self.at <= to && self.at + self.removed > from && (self.removed > 0 || self.at > from)
    }
}

/// A place in a file. Lines and columns are 0-based; `key` is a path or names an unsaved tab.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Loc {
    pub key: String,
    pub line: usize,
    pub col: usize,
}

/// Moves shorter than this many lines do not make a new history entry.
const NEAR: usize = 10;
const MAX_HISTORY: usize = 100;

#[derive(Debug, Default)]
pub struct NavHistory {
    items: Vec<Loc>,
    at: usize,
    jump: bool,
}

impl NavHistory {
    /// The next visit makes an entry even if it is near.
    pub fn mark_jump(&mut self) {
        self.jump = true;
    }

    /// The cursor is now at `loc`.
    pub fn visit(&mut self, loc: Loc) {
        let jump = std::mem::take(&mut self.jump);
        match self.items.get_mut(self.at) {
            Some(cur) if cur.key == loc.key && (cur.line == loc.line || !jump && cur.line.abs_diff(loc.line) < NEAR) => {
                *cur = loc;
            }
            Some(_) => {
                self.items.truncate(self.at + 1);
                self.items.push(loc);
                if self.items.len() > MAX_HISTORY {
                    self.items.remove(0);
                }
                self.at = self.items.len() - 1;
            }
            None => self.items.push(loc),
        }
    }

    pub fn go(&mut self, forward: bool) -> Option<Loc> {
        let next = if forward { self.at + 1 } else { self.at.checked_sub(1)? };
        let loc = self.items.get(next)?.clone();
        self.at = next;
        Some(loc)
    }

    pub fn edited(&mut self, key: &str, edit: LineEdit) {
        for l in self.items.iter_mut().filter(|l| l.key == key) {
            l.line = edit.map(l.line).unwrap_or(edit.at);
        }
    }

    pub fn rename_key(&mut self, old: &str, new: &str) {
        for l in self.items.iter_mut().filter(|l| l.key == old) {
            l.key = new.to_string();
        }
    }
}

/// How well `query` matches `text` when its letters appear in order; higher is better.
pub fn fuzzy_score(query: &str, text: &str) -> Option<i32> {
    let lower = |s: &str| s.chars().flat_map(char::to_lowercase).collect::<Vec<char>>();
    let (q, t) = (lower(query), lower(text));
    if q.is_empty() {
        return Some(0);
    }
    let contiguous = t.windows(q.len()).position(|w| w == q);
    let boundary = |i: usize| i == 0 || !t[i - 1].is_alphanumeric();
    if let Some(i) = contiguous {
        let place = if i == 0 { 400 } else if boundary(i) { 300 } else { 200 };
        return Some(place - t.len() as i32);
    }
    let mut score = 0;
    let mut from = 0;
    for c in q {
        let i = from + t[from..].iter().position(|x| *x == c)?;
        score += if boundary(i) { 10 } else { 1 };
        from = i + 1;
    }
    Some(score - t.len() as i32)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shift(old: &str, new: &str, line: usize) -> Option<usize> {
        LineEdit::between(old, new).map_or(Some(line), |e| e.map(line))
    }

    #[test]
    fn lines_move_with_the_text() {
        assert_eq!(shift("a\nb\nc", "a\n\nb\nc", 1), Some(2), "Enter before the line");
        assert_eq!(shift("a\nb\nc", "a\nb\nx\nc", 1), Some(1), "Enter after the line");
        assert_eq!(shift("a\nbb\nc", "a\nb\nb\nc", 1), Some(1), "line split");
        assert_eq!(shift("a\nb\nc", "a\nc", 1), None, "line deleted");
        assert_eq!(shift("a\nb\nc", "ab\nc", 1), Some(0), "lines joined");
        assert_eq!(shift("a\nb\nc", "a\nbx\nc", 1), Some(1), "typing in the line");
        assert_eq!(shift("a\nb\nc", "a\nbx\nc", 2), Some(2));
    }

    #[test]
    fn edits_inside_a_block_are_seen() {
        let e = |old: &str, new: &str| LineEdit::between(old, new).unwrap();
        let t = "p\n1\n2\nend\nx";
        assert!(!e(t, "p\n1\n2\nend\nxy").touches(0, 3));
        assert!(e(t, "p\n1\n2end\nx").touches(1, 2), "join with the line below the block");
        assert!(e(t, "p\n1\nn\n2\nend\nx").touches(1, 2));
        assert!(!e(t, "n\np\n1\n2\nend\nx").touches(0, 3), "line added above");
        assert!(!e(t, "pq\n1\n2\nend\nx").touches(1, 2));
    }

    #[test]
    fn history_goes_back_and_forward() {
        let at = |key: &str, line| Loc { key: key.into(), line, col: 0 };
        let mut h = NavHistory::default();
        assert_eq!(h.go(false), None);
        h.visit(at("a", 1));
        h.visit(at("a", 5));
        h.visit(at("a", 50));
        h.visit(at("b", 0));
        assert_eq!(h.go(false), Some(at("a", 50)));
        h.visit(at("a", 50));
        assert_eq!(h.go(false), Some(at("a", 5)), "near moves share an entry");
        assert_eq!(h.go(false), None);
        assert_eq!(h.go(true), Some(at("a", 50)));
        h.mark_jump();
        h.visit(at("a", 52));
        assert_eq!(h.go(true), None, "a new jump drops the entries ahead");
        h.edited("a", LineEdit { at: 0, removed: 0, added: 3 });
        assert_eq!(h.go(false), Some(at("a", 53)));
    }

    #[test]
    fn fuzzy_prefers_the_start_and_word_starts() {
        let s = |q, t| fuzzy_score(q, t);
        assert!(s("led", "led.asm") > s("led", "my_led.asm"));
        assert!(s("led", "my_led.asm") > s("led", "sled.asm"));
        assert!(s("led", "sled.asm") > s("led", "l_e_d.asm"));
        assert!(s("ÖD", "ödev.asm").is_some());
        assert_eq!(s("xyz", "led.asm"), None);
    }
}

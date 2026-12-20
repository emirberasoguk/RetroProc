//! Searching and planned replacing in one text, and searching in the files of a folder.

use regex::RegexBuilder;

pub use regex::Regex;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};

/// Files above this size are not searched.
pub const MAX_SEARCH_BYTES: u64 = 2 * 1024 * 1024;
const MAX_FILES: usize = 5000;
const MAX_ENTRIES: usize = 100_000;
const MAX_DEPTH: usize = 12;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Query {
    pub pattern: String,
    pub case: bool,
    pub regex: bool,
    pub word: bool,
}

impl Query {
    pub fn compile(&self) -> Result<Regex, String> {
        let mut pat = if self.regex { self.pattern.clone() } else { regex::escape(&self.pattern) };
        if self.word {
            pat = format!(r"\b(?:{pat})\b");
        }
        RegexBuilder::new(&pat)
            .case_insensitive(!self.case)
            .multi_line(true)
            .build()
            .map_err(|e| format!("Invalid regex: {e}"))
    }
}

/// A replacement of the characters `start..end`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// Turns increasing byte offsets into character offsets in one pass.
struct Chars<'a> {
    text: &'a str,
    byte: usize,
    chars: usize,
}

impl Chars<'_> {
    fn at(&mut self, byte: usize) -> usize {
        self.chars += self.text[self.byte..byte].chars().count();
        self.byte = byte;
        self.chars
    }
}

/// Matches as character ranges; only those fully inside `within` when it is given.
pub fn find(text: &str, re: &Regex, within: Option<(usize, usize)>) -> Vec<(usize, usize)> {
    let mut pos = Chars { text, byte: 0, chars: 0 };
    re.find_iter(text)
        .filter(|m| !m.is_empty())
        .map(|m| (pos.at(m.start()), pos.at(m.end())))
        .filter(|&(s, e)| within.is_none_or(|(a, b)| s >= a && e <= b))
        .collect()
}

/// Every replacement, without doing it. In a regex search `$1` in `by` is a group.
pub fn plan_replace(text: &str, q: &Query, by: &str, within: Option<(usize, usize)>) -> Result<Vec<Edit>, String> {
    let re = q.compile()?;
    let mut pos = Chars { text, byte: 0, chars: 0 };
    Ok(re
        .captures_iter(text)
        .filter_map(|c| {
            let m = c.get(0).filter(|m| !m.is_empty())?;
            let mut new = String::new();
            if q.regex {
                c.expand(by, &mut new);
            } else {
                new.push_str(by);
            }
            Some(Edit { start: pos.at(m.start()), end: pos.at(m.end()), text: new })
        })
        .filter(|e| within.is_none_or(|(a, b)| e.start >= a && e.end <= b))
        .collect())
}

/// Applies edits that are sorted and do not overlap.
pub fn apply_edits(text: &str, edits: &[Edit]) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut at = 0;
    for e in edits {
        let (start, end) = (e.start.clamp(at, chars.len()), e.end.clamp(at, chars.len()));
        out.extend(&chars[at..start]);
        out.push_str(&e.text);
        at = end.max(start);
    }
    out.extend(&chars[at..]);
    out
}

/// Where the cursor at `offset` goes when `edits` are applied.
pub fn map_offset(edits: &[Edit], offset: usize) -> usize {
    let mut delta = 0isize;
    for e in edits.iter().take_while(|e| e.start < offset) {
        let new = e.text.chars().count() as isize;
        let old = (e.end.min(offset) - e.start) as isize;
        delta += if e.end > offset { new.min(old) - old } else { new - old };
    }
    (offset as isize + delta).max(0) as usize
}

/// A line of a preview. `line` is 0-based.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LineChange {
    pub line: usize,
    pub before: String,
    pub after: String,
}

/// The lines the edits touch. Edits of one line are shown together; an edit over several lines is
/// shown with the line it starts on.
pub fn preview(text: &str, edits: &[Edit]) -> Vec<LineChange> {
    let mut out = Vec::new();
    let mut rest = edits;
    let mut start = 0;
    for (line, l) in text.split('\n').enumerate() {
        let end = start + l.chars().count();
        let n = rest.iter().take_while(|e| e.start <= end).count();
        if n > 0 {
            let local: Vec<Edit> = rest[..n]
                .iter()
                .map(|e| Edit { start: e.start - start, end: e.end.min(end) - start, text: e.text.clone() })
                .collect();
            out.push(LineChange { line, before: l.trim().into(), after: apply_edits(l, &local).trim().into() });
            rest = &rest[n..];
        }
        if rest.is_empty() {
            break;
        }
        start = end + 1;
    }
    out
}

/// File name filter such as `*.asm, *.inc, !test*`.
pub struct NameFilter {
    yes: Vec<Regex>,
    no: Vec<Regex>,
}

impl NameFilter {
    pub fn new(spec: &str) -> Self {
        let (mut yes, mut no) = (Vec::new(), Vec::new());
        for part in spec.split([',', ';', ' ']).filter(|p| !p.is_empty()) {
            let (list, glob) = match part.strip_prefix('!') {
                Some(g) => (&mut no, g),
                None => (&mut yes, part),
            };
            let pat = regex::escape(glob).replace(r"\*", ".*").replace(r"\?", ".");
            if let Ok(re) = RegexBuilder::new(&format!("^{pat}$")).case_insensitive(true).build() {
                list.push(re);
            }
        }
        Self { yes, no }
    }

    pub fn accepts(&self, name: &str) -> bool {
        (self.yes.is_empty() || self.yes.iter().any(|r| r.is_match(name))) && !self.no.iter().any(|r| r.is_match(name))
    }
}

/// Files below `root`, sorted. Hidden, `target` and `node_modules` folders are left out and links
/// to folders are not followed. The flag tells that a limit cut the list short.
pub fn list_files(root: &Path, filter: &NameFilter, stop: &AtomicBool) -> (Vec<PathBuf>, bool) {
    let mut out = Vec::new();
    let mut dirs = vec![(root.to_path_buf(), 0)];
    let mut seen = 0;
    let mut cut = false;
    while let Some((dir, depth)) = dirs.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        for entry in entries.flatten() {
            seen += 1;
            if seen > MAX_ENTRIES || out.len() >= MAX_FILES {
                out.sort();
                return (out, true);
            }
            if stop.load(Ordering::Relaxed) {
                return (out, true);
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            // `file_type` does not follow links, so a link to a folder is not a folder here.
            let Ok(kind) = entry.file_type() else { continue };
            if kind.is_dir() {
                if !name.starts_with('.') && name != "target" && name != "node_modules" && !filter.no.iter().any(|r| r.is_match(&name)) {
                    if depth < MAX_DEPTH {
                        dirs.push((entry.path(), depth + 1));
                    } else {
                        cut = true;
                    }
                }
            } else if filter.accepts(&name) && (kind.is_file() || entry.path().is_file()) {
                out.push(entry.path());
            }
        }
    }
    out.sort();
    (out, cut)
}

/// Whether a file can be searched: a regular one, not too large and without NUL bytes at its start.
pub fn is_searchable(path: &Path) -> bool {
    use std::io::Read;
    let regular = std::fs::metadata(path).is_ok_and(|m| m.is_file() && m.len() <= MAX_SEARCH_BYTES);
    let mut head = Vec::new();
    regular
        && std::fs::File::open(path).is_ok_and(|f| f.take(8192).read_to_end(&mut head).is_ok())
        && !head.contains(&0)
}

/// A match in a line. `line` is 0-based, the columns count characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hit {
    pub line: usize,
    pub start: usize,
    pub end: usize,
    pub text: String,
}

/// The first match of each line, up to `max` of them.
pub fn line_hits(text: &str, re: &Regex, max: usize) -> Vec<Hit> {
    text.split('\n')
        .enumerate()
        .filter_map(|(line, l)| {
            let l = l.strip_suffix('\r').unwrap_or(l);
            let m = re.find(l).filter(|m| !m.is_empty())?;
            let start = l[..m.start()].chars().count();
            Some(Hit { line, start, end: start + m.as_str().chars().count(), text: l.to_string() })
        })
        .take(max)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn q(pattern: &str, regex: bool) -> Query {
        Query { pattern: pattern.into(), regex, ..Default::default() }
    }

    #[test]
    fn finds_in_a_range_with_wide_characters() {
        let re = q("ax", false).compile().unwrap();
        let t = "ş\u{1F600} ax AX\nax";
        assert_eq!(find(t, &re, None), [(3, 5), (6, 8), (9, 11)]);
        assert_eq!(find(t, &re, Some((4, 9))), [(6, 8)]);
        assert!(find("abc", &q("x*", true).compile().unwrap(), None).is_empty());
        assert!(q("(", true).compile().is_err());
    }

    #[test]
    fn replace_plan_expands_groups_only_for_regex() {
        let t = "mov ax, 1\nmov bx, 2\n";
        let edits = plan_replace(t, &q(r"mov (\w+), (\d)", true), "xor $1, $2", None).unwrap();
        assert_eq!(apply_edits(t, &edits), "xor ax, 1\nxor bx, 2\n");
        let edits = plan_replace(t, &q("mov", false), "$1ğ", Some((5, t.len()))).unwrap();
        assert_eq!(apply_edits(t, &edits), "mov ax, 1\n$1ğ bx, 2\n");
        assert_eq!(preview(t, &edits), [LineChange { line: 1, before: "mov bx, 2".into(), after: "$1ğ bx, 2".into() }]);
    }

    #[test]
    fn preview_groups_edits_by_line() {
        let t = "a a\nb\na";
        let edits = plan_replace(t, &q("a", false), "cc", None).unwrap();
        let p = preview(t, &edits);
        assert_eq!(p.iter().map(|l| (l.line, l.after.as_str())).collect::<Vec<_>>(), [(0, "cc cc"), (2, "cc")]);
        let join = plan_replace(t, &q(r"a\nb", true), "x", None).unwrap();
        assert_eq!(preview(t, &join)[0].after, "a x");
        assert_eq!(apply_edits(t, &join), "a x\na");
    }

    #[test]
    fn cursor_follows_edits() {
        let edits = [Edit { start: 2, end: 4, text: "wxyz".into() }, Edit { start: 6, end: 6, text: "q".into() }];
        assert_eq!([0, 2, 3, 4, 5, 7].map(|o| map_offset(&edits, o)), [0, 2, 3, 6, 7, 10]);
    }

    #[test]
    fn name_filter() {
        let f = NameFilter::new("*.asm, *.INC !test*");
        assert!(f.accepts("a.ASM") && f.accepts("b.inc"));
        assert!(!f.accepts("test1.asm") && !f.accepts("a.asm.txt"));
        assert!(NameFilter::new("").accepts("anything"));
    }

    #[test]
    fn lists_files_without_following_links_or_hidden_folders() {
        let dir = std::env::temp_dir().join(format!("emu8086_search_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for d in ["sub/deep", ".git", "target"] {
            std::fs::create_dir_all(dir.join(d)).unwrap();
        }
        for f in ["a.asm", "sub/b.asm", "sub/deep/c.inc", ".git/d.asm", "target/e.asm", "f.txt"] {
            std::fs::write(dir.join(f), "nop\n").unwrap();
        }
        std::fs::write(dir.join("bin.asm"), b"MZ\0\0nop").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(&dir, dir.join("sub/loop")).unwrap();
        let (files, cut) = list_files(&dir, &NameFilter::new("*.asm *.inc"), &AtomicBool::new(false));
        let names: Vec<String> = files.iter().map(|f| f.strip_prefix(&dir).unwrap().to_string_lossy().replace('\\', "/")).collect();
        assert_eq!(names, ["a.asm", "bin.asm", "sub/b.asm", "sub/deep/c.inc"]);
        assert!(!cut);
        assert!(is_searchable(&files[0]) && !is_searchable(&files[1]) && !is_searchable(&dir));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn line_hits_trim_cr_and_stop() {
        let re = q("ax$", true).compile().unwrap();
        let hits = line_hits("ğ ax\r\nbx\nax\nax", &re, 2);
        assert_eq!(hits.iter().map(|h| (h.line, h.start, h.end)).collect::<Vec<_>>(), [(0, 2, 4), (2, 0, 2)]);
    }
}

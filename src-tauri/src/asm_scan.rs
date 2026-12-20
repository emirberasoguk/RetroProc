//! Line-based look at assembly source: definitions, blocks and word uses. It needs no successful
//! assembly, so the editor and the language server can use it while the program is unfinished.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymKind {
    Segment,
    Proc,
    Macro,
    Label,
    Data,
    Const,
}

impl SymKind {
    pub fn name(self) -> &'static str {
        match self {
            SymKind::Segment => "segment",
            SymKind::Proc => "proc",
            SymKind::Macro => "macro",
            SymKind::Label => "label",
            SymKind::Data => "var",
            SymKind::Const => "equ",
        }
    }
}

/// A definition. Lines and columns are 0-based; columns count characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Sym {
    pub name: String,
    pub kind: SymKind,
    pub line: usize,
    pub col: usize,
    /// Last line of a closed SEGMENT, PROC or MACRO block; otherwise `line`.
    pub end: usize,
    /// How many blocks enclose the definition.
    pub depth: usize,
}

pub fn is_ident_start(c: char) -> bool {
    c.is_ascii_alphabetic() || matches!(c, '_' | '.' | '@' | '$')
}

pub fn is_ident(c: char) -> bool {
    is_ident_start(c) || c.is_ascii_digit()
}

/// Words of a line as (start, end) character columns, without those in comments and strings.
pub fn words(chars: &[char]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < chars.len() {
        match chars[i] {
            ';' => break,
            q @ ('\'' | '"') => {
                i += 1;
                while i < chars.len() && chars[i] != q {
                    i += 1;
                }
                i += 1;
            }
            c if is_ident(c) => {
                let start = i;
                while i < chars.len() && is_ident(chars[i]) {
                    i += 1;
                }
                out.push((start, i));
            }
            _ => i += 1,
        }
    }
    out
}

/// Definitions in source order.
pub fn scan(text: &str) -> Vec<Sym> {
    let mut out: Vec<Sym> = Vec::new();
    let mut open: Vec<usize> = Vec::new();
    for (line, raw) in text.split('\n').enumerate() {
        let chars: Vec<char> = raw.chars().collect();
        let all = words(&chars);
        let word = |w: &(usize, usize)| chars[w.0..w.1].iter().collect::<String>();
        let mut rest = all.as_slice();
        let mut add = |w: &(usize, usize), kind: SymKind, depth: usize| {
            out.push(Sym { name: word(w), kind, line, col: w.0, end: line, depth });
            out.len() - 1
        };
        // `name:` but not a segment prefix such as `es:[bx]`
        while let Some(w) = rest.first() {
            let after = chars[w.1..].iter().position(|c| !c.is_whitespace()).map(|p| w.1 + p);
            let label = is_ident_start(chars[w.0]) && after.is_some_and(|p| chars[p] == ':' && chars.get(p + 1) != Some(&'['));
            let first = chars[..w.0].iter().all(|c| c.is_whitespace() || *c == ':') || rest.len() < all.len();
            if !label || !first {
                break;
            }
            add(w, SymKind::Label, open.len());
            rest = &rest[1..];
        }
        let upper: Vec<String> = rest.iter().take(2).map(|w| word(w).to_ascii_uppercase()).collect();
        let named = rest.first().is_some_and(|w| is_ident_start(chars[w.0]));
        let kind = match upper.get(1).map(String::as_str) {
            _ if !named => None,
            Some("PROC") => Some(SymKind::Proc),
            Some("MACRO") => Some(SymKind::Macro),
            Some("SEGMENT") => Some(SymKind::Segment),
            Some("EQU") => Some(SymKind::Const),
            Some("DB" | "DW" | "DD" | "DQ" | "DT") => Some(SymKind::Data),
            _ => None,
        };
        if let Some(kind) = kind {
            let idx = add(&rest[0], kind, open.len());
            if matches!(kind, SymKind::Proc | SymKind::Macro | SymKind::Segment) {
                open.push(idx);
            }
            continue;
        }
        let closes = match upper.iter().find_map(|u| match u.as_str() {
            "ENDP" => Some(SymKind::Proc),
            "ENDM" => Some(SymKind::Macro),
            "ENDS" => Some(SymKind::Segment),
            _ => None,
        }) {
            Some(k) => k,
            None => continue,
        };
        if let Some(pos) = open.iter().rposition(|&i| out[i].kind == closes) {
            out[open[pos]].end = line;
            open.truncate(pos);
        }
    }
    // An unclosed block gives no depth to what follows it.
    if let Some(&first) = open.first() {
        for i in first + 1..out.len() {
            let lost = open.iter().filter(|&&o| o < i).count();
            out[i].depth = out[i].depth.saturating_sub(lost);
        }
    }
    out
}

/// Blocks that can be folded, as (first line, last line).
pub fn folds(text: &str) -> Vec<(usize, usize)> {
    scan(text).iter().filter(|s| s.end > s.line + 1).map(|s| (s.line, s.end)).collect()
}

/// Uses of `word` outside comments and strings, as (line, start column, end column).
pub fn occurrences(text: &str, word: &str) -> Vec<(usize, usize, usize)> {
    let mut out = Vec::new();
    for (line, raw) in text.split('\n').enumerate() {
        if raw.len() < word.len() {
            continue;
        }
        let chars: Vec<char> = raw.chars().collect();
        for (a, b) in words(&chars) {
            if chars[a..b].iter().collect::<String>().eq_ignore_ascii_case(word) {
                out.push((line, a, b));
            }
        }
    }
    out
}

/// Files named by `INCLUDE` lines.
pub fn includes(text: &str) -> Vec<String> {
    text.lines()
        .filter_map(|l| {
            let l = l.trim();
            let rest = l.get(..7).filter(|k| k.eq_ignore_ascii_case("include")).map(|_| &l[7..])?;
            if !rest.starts_with(|c: char| c.is_whitespace() || c == '\'' || c == '"') {
                return None;
            }
            let rest = rest.split(';').next().unwrap_or("").trim().trim_matches(|c| c == '\'' || c == '"');
            (!rest.is_empty()).then(|| rest.to_string())
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SRC: &str = "org 100h\nstart: mov ax, es:[bx] ; not: a label\nmsg db 'x: y', 0\nMAX equ 5\n\
        data segment\n n dw 1\nends\ntopla PROC\n  don: ret\ntopla ENDP\nm1 macro a\n nop\nendm\n";

    fn brief(text: &str) -> Vec<(String, &'static str, usize, usize, usize)> {
        scan(text).into_iter().map(|s| (s.name, s.kind.name(), s.line, s.end, s.depth)).collect()
    }

    #[test]
    fn finds_definitions_and_blocks() {
        let want = [
            ("start", "label", 1, 1, 0),
            ("msg", "var", 2, 2, 0),
            ("MAX", "equ", 3, 3, 0),
            ("data", "segment", 4, 6, 0),
            ("n", "var", 5, 5, 1),
            ("topla", "proc", 7, 9, 0),
            ("don", "label", 8, 8, 1),
            ("m1", "macro", 10, 12, 0),
        ];
        let got = brief(SRC);
        assert_eq!(got.len(), want.len(), "{got:?}");
        for (g, w) in got.iter().zip(want) {
            assert_eq!((g.0.as_str(), g.1, g.2, g.3, g.4), w);
        }
        assert_eq!(folds(SRC), [(4, 6), (7, 9), (10, 12)]);
    }

    #[test]
    fn unclosed_block_does_not_nest_the_rest() {
        assert_eq!(brief("p proc\nret\nx db 1\n"), [("p".into(), "proc", 0, 0, 0), ("x".into(), "var", 2, 2, 0)]);
    }

    #[test]
    fn occurrences_skip_comments_strings_and_parts_of_words() {
        let t = "say dw 1\nmov ax, SAY ; say\nmsg db 'ğ', say, \"say\"\nmov sayi, 1";
        assert_eq!(occurrences(t, "say"), [(0, 0, 3), (1, 8, 11), (2, 12, 15)]);
    }

    #[test]
    fn include_names() {
        assert_eq!(includes("include 'a b.inc' ; x\nINCLUDE emu8086.inc\nincludes: nop"), ["a b.inc", "emu8086.inc"]);
        assert_eq!(includes("şşşşş\n"), Vec::<String>::new());
    }
}

//! Everyday editing helpers that work on text and character offsets, without any GUI:
//! bracket and quote pairing, indent after labels, selection growing and text transforms.

/// A replacement of the characters `start..end` and the selection afterwards.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub start: usize,
    pub end: usize,
    pub text: String,
    /// Selection after the edit: `(anchor, head)`; equal for a plain cursor.
    pub select: (usize, usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ctx {
    Code,
    Comment,
    Str(char),
}

/// Whether the end of `prefix` (the text of the line before the cursor) is code, a comment
/// (after `;`) or inside a quoted string.
fn context(prefix: &str) -> Ctx {
    let mut ctx = Ctx::Code;
    for c in prefix.chars() {
        ctx = match (ctx, c) {
            (Ctx::Code, ';') => Ctx::Comment,
            (Ctx::Code, '"' | '\'') => Ctx::Str(c),
            (Ctx::Str(q), c) if c == q => Ctx::Code,
            (other, _) => other,
        };
    }
    ctx
}

fn closer(c: char) -> Option<char> {
    match c {
        '(' => Some(')'),
        '[' => Some(']'),
        '{' => Some('}'),
        _ => None,
    }
}

fn line_prefix(chars: &[char], at: usize) -> String {
    let from = chars[..at].iter().rposition(|&c| c == '\n').map_or(0, |i| i + 1);
    chars[from..at].iter().collect()
}

/// What typing `typed` at the cursor (or over the selection `sel`) should do instead of the
/// plain insert; `None` means let the text view insert it. `bs` is for Backspace.
pub fn auto_pair(text: &str, sel: (usize, usize), typed: char) -> Option<Edit> {
    let chars: Vec<char> = text.chars().collect();
    let (s, e) = (sel.0.min(sel.1).min(chars.len()), sel.0.max(sel.1).min(chars.len()));
    let ctx = context(&line_prefix(&chars, s));
    let next = chars.get(e).copied();
    let is_quote = typed == '"' || typed == '\'';
    if let Some(close) = closer(typed).or(is_quote.then_some(typed)) {
        if s != e {
            // Wrap the selection; it stays selected inside.
            if is_quote && ctx == Ctx::Comment {
                return None;
            }
            let inner: String = chars[s..e].iter().collect();
            return Some(Edit { start: s, end: e, text: format!("{typed}{inner}{close}"), select: (s + 1, e + 1) });
        }
        let boundary = next.is_none_or(|n| n.is_whitespace() || ")]},;".contains(n));
        if is_quote {
            if ctx == Ctx::Comment {
                return None;
            }
            if next == Some(typed) && ctx == Ctx::Str(typed) {
                return Some(Edit { start: s, end: s, text: String::new(), select: (s + 1, s + 1) });
            }
            let prev = s.checked_sub(1).map(|i| chars[i]);
            if ctx != Ctx::Code || !boundary || prev.is_some_and(|p| p.is_alphanumeric() || p == typed || p == '\\') {
                return None;
            }
        } else if ctx != Ctx::Code && ctx != Ctx::Comment || !boundary {
            return None;
        }
        return Some(Edit { start: s, end: s, text: format!("{typed}{close}"), select: (s + 1, s + 1) });
    }
    // Typing a closer over the same closer steps past it.
    if matches!(typed, ')' | ']' | '}') && s == e && next == Some(typed) {
        return Some(Edit { start: s, end: s, text: String::new(), select: (s + 1, s + 1) });
    }
    None
}

/// Backspace between an empty pair such as `()` or `""` removes both.
pub fn backspace_pair(text: &str, at: usize) -> Option<Edit> {
    let chars: Vec<char> = text.chars().collect();
    let (prev, next) = (chars.get(at.checked_sub(1)?)?, chars.get(at)?);
    let quotes = matches!(prev, '"' | '\'') && prev == next && context(&line_prefix(&chars, at - 1)) != Ctx::Comment;
    (closer(*prev) == Some(*next) || quotes)
        .then(|| Edit { start: at - 1, end: at + 1, text: String::new(), select: (at - 1, at - 1) })
}

/// Indent for the line after `prev_line` (the line the cursor was on when Enter was pressed).
/// Copies its indent; a label, `PROC`, `SEGMENT` or `MACRO` line adds one level, and `ENDP`,
/// `ENDS` or `ENDM` goes back to the left edge.
pub fn next_line_indent(prev_line: &str, tab_size: usize, use_spaces: bool, smart: bool) -> String {
    let base: String = prev_line.chars().take_while(|c| *c == ' ' || *c == '\t').collect();
    if !smart {
        return base;
    }
    let code = prev_line.split(';').next().unwrap_or("").trim();
    let lower = code.to_ascii_lowercase();
    let words: Vec<&str> = lower.split_whitespace().collect();
    let last = words.last().copied().unwrap_or("");
    let opens = code.ends_with(':') && !code.contains(char::is_whitespace)
        || matches!(words.as_slice(), [_, "proc" | "segment" | "macro", ..] | ["proc" | "segment" | "macro", ..])
        || last == ":" ;
    let closes = matches!(words.as_slice(), [_, "endp" | "ends" | "endm"] | ["endp" | "ends" | "endm"]);
    let unit = if use_spaces { " ".repeat(tab_size) } else { "\t".to_string() };
    if closes {
        String::new()
    } else if opens {
        format!("{base}{unit}")
    } else {
        base
    }
}

fn is_word(c: char) -> bool {
    c.is_alphanumeric() || c == '_' || c == '@' || c == '$'
}

/// Grows the selection `(s, e)` one step: word, line text, whole line, enclosing brackets,
/// the block between blank lines, then the whole file. `None` when nothing is larger.
pub fn expand_selection(text: &str, sel: (usize, usize)) -> Option<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len();
    let (s, e) = (sel.0.min(sel.1).min(n), sel.0.max(sel.1).min(n));
    let mut cands: Vec<(usize, usize)> = Vec::new();
    let (mut ws, mut we) = (s, e);
    while ws > 0 && is_word(chars[ws - 1]) {
        ws -= 1;
    }
    while we < n && is_word(chars[we]) {
        we += 1;
    }
    cands.push((ws, we));
    let ls = chars[..s].iter().rposition(|&c| c == '\n').map_or(0, |i| i + 1);
    let e_eff = if e > s && chars[e - 1] == '\n' { e - 1 } else { e };
    let le = chars[e_eff..].iter().position(|&c| c == '\n').map_or(n, |i| e_eff + i);
    let mut ts = ls;
    while ts < le && chars[ts].is_whitespace() {
        ts += 1;
    }
    let mut te = le;
    while te > ts && chars[te - 1].is_whitespace() {
        te -= 1;
    }
    cands.push((ts, te));
    cands.push((ls, (le + 1).min(n)));
    // Enclosing bracket pairs, innermost first.
    let mut stack: Vec<usize> = Vec::new();
    let mut pairs: Vec<(usize, usize)> = Vec::new();
    for (i, &c) in chars.iter().enumerate() {
        if closer(c).is_some() {
            stack.push(i);
        } else if matches!(c, ')' | ']' | '}') {
            if let Some(o) = stack.pop() {
                if closer(chars[o]) == Some(c) {
                    pairs.push((o, i));
                }
            }
        }
    }
    pairs.sort_by_key(|(o, c)| c - o);
    for (o, c) in pairs {
        cands.push((o + 1, c));
        cands.push((o, c + 1));
    }
    // Block: lines around the cursor up to blank lines.
    let mut bs = ls;
    while bs > 0 {
        let prev_start = chars[..bs - 1].iter().rposition(|&c| c == '\n').map_or(0, |i| i + 1);
        if chars[prev_start..bs - 1].iter().all(|c| c.is_whitespace()) {
            break;
        }
        bs = prev_start;
    }
    let mut be = le;
    while be < n {
        let next_end = chars[be + 1..].iter().position(|&c| c == '\n').map_or(n, |i| be + 1 + i);
        if chars[be + 1..next_end].iter().all(|c| c.is_whitespace()) {
            break;
        }
        be = next_end;
    }
    cands.push((bs, be));
    cands.push((0, n));
    cands
        .into_iter()
        .filter(|&(a, b)| a <= s && b >= e && (a, b) != (s, e) && a < b)
        .min_by_key(|&(a, b)| b - a)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Transform {
    Upper,
    Lower,
    SwapCase,
    SortLines,
    SortLinesDesc,
    TrimTrailing,
}

/// Applies `t` to `text` (a selection, or the whole file). Sorting and trimming keep the final
/// line end of the text.
pub fn transform(text: &str, t: Transform) -> String {
    match t {
        Transform::Upper => text.to_uppercase(),
        Transform::Lower => text.to_lowercase(),
        Transform::SwapCase => text
            .chars()
            .flat_map(|c| if c.is_uppercase() { c.to_lowercase().collect::<Vec<_>>() } else { c.to_uppercase().collect() })
            .collect(),
        Transform::SortLines | Transform::SortLinesDesc => {
            let (body, tail) = text.strip_suffix('\n').map_or((text, ""), |b| (b, "\n"));
            let mut lines: Vec<&str> = body.split('\n').collect();
            lines.sort_by_key(|l| l.to_lowercase());
            if t == Transform::SortLinesDesc {
                lines.reverse();
            }
            format!("{}{tail}", lines.join("\n"))
        }
        Transform::TrimTrailing => {
            let (body, tail) = text.strip_suffix('\n').map_or((text, ""), |b| (b, "\n"));
            let lines: Vec<&str> = body.split('\n').map(|l| l.trim_end_matches([' ', '\t', '\r'])).collect();
            format!("{}{tail}", lines.join("\n"))
        }
    }
}

/// Comments every line in `start_line..=end_line` (1-based) with `; `, except ones that already are.
pub fn comment_lines(text: &str, start_line: usize, end_line: usize) -> String {
    let mut lines: Vec<String> = text.split('\n').map(String::from).collect();
    for (i, l) in lines.iter_mut().enumerate() {
        if i + 1 >= start_line && i < end_line && !l.trim().is_empty() && !l.trim_start().starts_with(';') {
            let ws = l.len() - l.trim_start().len();
            l.insert_str(ws, "; ");
        }
    }
    lines.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apply(text: &str, e: &Edit) -> String {
        let c: Vec<char> = text.chars().collect();
        let mut out: String = c[..e.start].iter().collect();
        out.push_str(&e.text);
        out.extend(&c[e.end..]);
        out
    }

    #[test]
    fn brackets_pair_wrap_and_step_over() {
        let e = auto_pair("mov ax, ", (8, 8), '[').unwrap();
        assert_eq!((apply("mov ax, ", &e).as_str(), e.select), ("mov ax, []", (9, 9)));
        // wrap a selection
        let e = auto_pair("mov ax, bx", (8, 10), '[').unwrap();
        assert_eq!((apply("mov ax, bx", &e).as_str(), e.select), ("mov ax, [bx]", (9, 11)));
        // no pairing before a word character
        assert!(auto_pair("x", (0, 0), '(').is_none());
        // typing the closer steps over it
        let e = auto_pair("[]", (1, 1), ']').unwrap();
        assert_eq!((apply("[]", &e).as_str(), e.select), ("[]", (2, 2)));
        assert!(auto_pair("[x", (2, 2), ']').is_none());
    }

    #[test]
    fn quotes_follow_code_comment_and_string_context() {
        let e = auto_pair("db ", (3, 3), '\'').unwrap();
        assert_eq!(apply("db ", &e), "db ''");
        assert!(auto_pair("db 'a", (5, 5), '"').is_none(), "inside a string");
        assert!(auto_pair("mov ax, 1 ; it", (14, 14), '\'').is_none(), "in a comment");
        assert!(auto_pair("mov ax, 1 ; ", (12, 12), '"').is_none(), "in a comment");
        assert!(auto_pair("it", (2, 2), '\'').is_none(), "apostrophe after a word");
        let e = auto_pair("db ''", (4, 4), '\'').unwrap();
        assert_eq!(e.select, (5, 5), "steps over the closing quote");
        assert!(auto_pair("; note", (2, 6), '"').is_none(), "no wrapping in a comment");
    }

    #[test]
    fn backspace_removes_empty_pairs() {
        let e = backspace_pair("a[]b", 2).unwrap();
        assert_eq!(apply("a[]b", &e), "ab");
        assert!(backspace_pair("a[x]", 2).is_none());
        assert!(backspace_pair("[]", 0).is_none());
    }

    #[test]
    fn indent_after_labels_and_procs() {
        assert_eq!(next_line_indent("start:", 4, true, true), "    ");
        assert_eq!(next_line_indent("start:   ; go", 4, true, true), "    ");
        assert_eq!(next_line_indent("main PROC", 4, false, true), "\t");
        assert_eq!(next_line_indent("    mov ax, 1", 4, true, true), "    ");
        assert_eq!(next_line_indent("    mov ax, 1", 4, true, false), "    ");
        assert_eq!(next_line_indent("main ENDP", 4, true, true), "");
        assert_eq!(next_line_indent("    ret ; end:", 4, true, true), "    ");
        assert_eq!(next_line_indent("start:", 4, true, false), "");
        assert_eq!(next_line_indent("    jmp short:x", 4, true, true), "    ");
    }

    #[test]
    fn selection_grows_step_by_step() {
        let t = "start:\n    mov ax, [bx+si]\n    ret\n\nnext:\n";
        let at = t.find("bx").unwrap() + 1; // inside "bx"
        let mut sel = (at, at);
        let mut seen = Vec::new();
        while let Some(n) = expand_selection(t, sel) {
            seen.push(t.chars().skip(n.0).take(n.1 - n.0).collect::<String>());
            sel = n;
        }
        assert_eq!(seen[0], "bx");
        assert_eq!(seen[1], "bx+si");
        assert_eq!(seen[2], "[bx+si]");
        assert_eq!(seen[3], "mov ax, [bx+si]");
        assert_eq!(seen[4], "    mov ax, [bx+si]\n");
        assert_eq!(seen[5], "start:\n    mov ax, [bx+si]\n    ret");
        assert_eq!(seen.last().unwrap(), t);
    }

    #[test]
    fn transforms() {
        assert_eq!(transform("mov Ax", Transform::Upper), "MOV AX");
        assert_eq!(transform("mov Ax", Transform::Lower), "mov ax");
        assert_eq!(transform("mOv", Transform::SwapCase), "MoV");
        assert_eq!(transform("b\nA\nc\n", Transform::SortLines), "A\nb\nc\n");
        assert_eq!(transform("b\nA\nc", Transform::SortLinesDesc), "c\nb\nA");
        assert_eq!(transform("a  \n\tb \t\nc\n", Transform::TrimTrailing), "a\n\tb\nc\n");
    }

    #[test]
    fn block_comment_skips_commented_lines() {
        assert_eq!(comment_lines("a\n  b\n; c\n\nd", 1, 3), "; a\n  ; b\n; c\n\nd");
    }
}

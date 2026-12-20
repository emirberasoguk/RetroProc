//! Source formatter: columns, spacing, one letter case, labels on their own line and an empty
//! line around procedures.
//!
//! Only white space and the case of names change, never text in quotes, so the program assembles
//! to the same bytes. `format` keeps every line where it is; `tidy` also adds and removes lines.

use std::collections::HashMap;

use crate::assembler::lexer::{is_ident_cont, strip_comments};
use crate::{asm_scan, knowledge};

/// Operands start this many columns after the mnemonic.
const MNEMONIC_WIDTH: usize = 8;
/// Longer lines keep their comment right behind them instead of pushing the whole column away.
const MAX_COMMENT_COLUMN: usize = 60;

const TO_MARGIN: &[&str] = &[
    "ORG", "END", "INCLUDE", "NAME", "TITLE", "PAGE", "SUBTTL", "ASSUME", "SEGMENT", "ENDS", "PROC", "ENDP", "MACRO",
    "ENDM", "PUBLIC", "EXTRN", "GROUP",
];
const AFTER_NAME: &[&str] = &["PROC", "ENDP", "SEGMENT", "ENDS", "MACRO", "LABEL", "GROUP"];
const DATA: &[&str] = &["DB", "DW", "DD", "DQ", "DT"];
const PREFIXES: &[&str] = &["REP", "REPE", "REPZ", "REPNE", "REPNZ", "LOCK"];

enum Line {
    /// Not to be touched, except for spaces at the end.
    Raw(String),
    /// A comment alone, with the column it was in.
    Comment {
        text: String,
        column: usize,
    },
    Code {
        code: Code,
        comment: String,
        comment_column: usize,
    },
}

enum Code {
    Done(String),
    /// `name op rest`; names and operations of neighbouring lines share a column.
    Data {
        name: String,
        op: String,
        rest: String,
    },
}

/// Follows `COMMENT *` blocks and the END line; what is in or after them is not code.
#[derive(Default)]
struct Regions {
    block_comment: Option<char>,
    ended: bool,
}

impl Regions {
    /// Whether the next line must stay as it is.
    fn raw(&mut self, line: &str) -> bool {
        if self.ended {
            return true;
        }
        if let Some(d) = self.block_comment {
            if line.contains(d) {
                self.block_comment = None;
            }
            return true;
        }
        let code = strip_comments(line).trim();
        if code.get(..7).is_some_and(|w| w.eq_ignore_ascii_case("COMMENT")) && code[7..].starts_with([' ', '\t']) {
            let rest = code[7..].trim_start();
            self.block_comment = rest.chars().next().filter(|d| !rest[d.len_utf8()..].contains(*d));
            return true;
        }
        self.ended = word(code).eq_ignore_ascii_case("END") && !code[3..].trim_start().starts_with(':');
        false
    }
}

/// The formatted program. Each item holds the new lines for one old line: none when it was an
/// extra empty line, more when a label or an empty line was split off in front of it.
pub fn tidy(src: &str, indent: usize) -> Vec<Vec<String>> {
    #[derive(Clone, Copy, PartialEq)]
    enum Kind {
        Blank,
        Comment,
        /// PROC, MACRO or SEGMENT
        Open,
        Close,
        Code,
        Raw,
    }
    let old: Vec<&str> = src.split('\n').collect();
    let cr = if src.contains("\r\n") { "\r" } else { "" };
    let mut regions = Regions::default();
    let kinds: Vec<Kind> = old
        .iter()
        .map(|line| {
            let code = strip_comments(line).trim();
            if regions.raw(line) {
                Kind::Raw
            } else if code.is_empty() {
                if line.trim().is_empty() { Kind::Blank } else { Kind::Comment }
            } else {
                let first = word(code);
                let second = word(code[first.len()..].trim_start());
                let is = |list: &[&str]| list.iter().any(|w| w.eq_ignore_ascii_case(first) || w.eq_ignore_ascii_case(second));
                if is(&["PROC", "MACRO", "SEGMENT"]) {
                    Kind::Open
                } else if is(&["ENDP", "ENDM", "ENDS"]) {
                    Kind::Close
                } else {
                    Kind::Code
                }
            }
        })
        .collect();
    if kinds.iter().all(|k| *k == Kind::Blank) {
        return old.iter().map(|l| vec![l.to_string()]).collect();
    }

    let mut groups: Vec<Vec<String>> = Vec::with_capacity(old.len());
    // The line before the current one in the result, and the last one that is not a comment.
    let (mut above, mut above_code) = (Kind::Blank, Kind::Blank);
    for (i, line) in old.iter().enumerate() {
        let kind = kinds[i];
        if kind == Kind::Blank {
            groups.push(if above == Kind::Blank { vec![] } else { vec![line.to_string()] });
            above = Kind::Blank;
            continue;
        }
        // Comments right above a procedure belong to it.
        let heads = kinds[i..].iter().find(|k| **k != Kind::Comment).copied().unwrap_or(Kind::Blank);
        let starts_block = heads == Kind::Open && above != Kind::Comment && above_code != Kind::Open;
        let follows_block = above == Kind::Close && kind != Kind::Close;
        let mut group = Vec::new();
        if kind != Kind::Raw && above != Kind::Blank && (starts_block || follows_block) {
            group.push(cr.to_string());
        }
        if kind == Kind::Code {
            split_labels(line, cr, &mut group);
        } else {
            group.push(line.to_string());
        }
        groups.push(group);
        above = kind;
        if kind != Kind::Comment {
            above_code = kind;
        }
    }

    let all: Vec<&str> = groups.iter().flatten().map(String::as_str).collect();
    let done = format(&all.join("\n"), indent);
    let mut done = done.split('\n');
    for line in groups.iter_mut().flatten() {
        *line = done.next().unwrap_or_default().to_string();
    }
    groups
}

/// The text of the lines from `tidy`.
pub fn join(lines: &[Vec<String>]) -> String {
    lines.iter().flatten().map(String::as_str).collect::<Vec<_>>().join("\n")
}

/// `start: mov ax, 5` becomes two lines; data stays behind its label.
fn split_labels(line: &str, cr: &str, out: &mut Vec<String>) {
    let mut line = line.to_string();
    while let Some(code) = squash(strip_comments(&line).trim()) {
        let label = word(&code);
        let Some(rest) = code[label.len()..].trim_start().strip_prefix(':').map(str::trim_start) else { break };
        let first = word(rest);
        let second = word(rest[first.len()..].trim_start());
        let stays = |w: &str| {
            [DATA, AFTER_NAME, &["EQU"]].iter().any(|list| list.iter().any(|x| x.eq_ignore_ascii_case(w)))
        };
        if label.is_empty() || first.is_empty() || is_segment(label) || stays(first) || stays(second) {
            break;
        }
        let Some(colon) = line.find(':') else { break };
        out.push(format!("{}{cr}", &line[..=colon]));
        // Padded, so that a comment keeps its column.
        line = format!("{:1$}{2}", "", line[..=colon].chars().count(), &line[colon + 1..]);
    }
    out.push(line);
}

fn is_segment(w: &str) -> bool {
    ["CS", "DS", "ES", "SS"].iter().any(|s| s.eq_ignore_ascii_case(w))
}

/// How names are written: user names as in their definition, the rest in the case most are in.
struct Names {
    defined: HashMap<String, String>,
    upper: bool,
}

impl Names {
    fn new(src: &str) -> Self {
        let mut names = Names { defined: HashMap::new(), upper: false };
        for s in asm_scan::scan(src) {
            names.defined.entry(s.name.to_ascii_uppercase()).or_insert(s.name);
        }
        let (mut upper, mut lower) = (0, 0);
        for line in src.split('\n') {
            let chars: Vec<char> = line.chars().collect();
            for (a, b) in asm_scan::words(&chars) {
                let w: String = chars[a..b].iter().collect();
                if names.reserved(&w) {
                    upper += !w.contains(|c: char| c.is_ascii_lowercase()) as usize;
                    lower += !w.contains(|c: char| c.is_ascii_uppercase()) as usize;
                }
            }
        }
        names.upper = upper > lower;
        names
    }

    fn reserved(&self, w: &str) -> bool {
        let bare = w.trim_start_matches(['.', '@']);
        !self.defined.contains_key(&w.to_ascii_uppercase())
            && (knowledge::is_instruction(bare)
                || knowledge::is_register(bare)
                || knowledge::is_directive(bare)
                || [TO_MARGIN, AFTER_NAME, DATA].iter().any(|l| l.iter().any(|x| x.eq_ignore_ascii_case(bare))))
    }

    fn write(&self, code: &str) -> String {
        let chars: Vec<char> = code.chars().collect();
        let mut words = asm_scan::words(&chars);
        // The rest of these lines is free text or a file name.
        if ["INCLUDE", "TITLE", "SUBTTL", "NAME"].iter().any(|w| w.eq_ignore_ascii_case(word(code))) {
            words.truncate(1);
        }
        let mut out = String::with_capacity(code.len());
        let mut at = 0;
        for (a, b) in words {
            out.extend(&chars[at..a]);
            let w: String = chars[a..b].iter().collect();
            match self.defined.get(&w.to_ascii_uppercase()) {
                Some(name) => out.push_str(name),
                None if !self.reserved(&w) => out.push_str(&w),
                None if self.upper => out.push_str(&w.to_ascii_uppercase()),
                None => out.push_str(&w.to_ascii_lowercase()),
            }
            at = b;
        }
        out.extend(&chars[at..]);
        out
    }
}

/// No spaces inside brackets: `[ bx + si ]`, `dup ( 0 )` and `es : [di]`.
fn tighten(code: &str) -> String {
    let chars: Vec<char> = code.chars().collect();
    let mut out = String::with_capacity(code.len());
    let mut quote = None;
    let mut depth = 0usize;
    for (i, &c) in chars.iter().enumerate() {
        if let Some(q) = quote {
            out.push(c);
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '\'' | '"' => quote = Some(c),
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            ' ' => {
                let next = chars.get(i + 1).copied().unwrap_or(' ');
                let sign = |c: char| depth > 0 && matches!(c, '+' | '-' | '*');
                let last_word = |s: &str| s.rsplit(|c: char| !is_ident_cont(c)).next().unwrap_or("").to_string();
                let drop = out.ends_with(|p: char| matches!(p, '[' | '(') || sign(p))
                    || matches!(next, ']' | ')')
                    || sign(next)
                    || (next == '(' && last_word(&out).eq_ignore_ascii_case("DUP"))
                    || (next == ':' && is_segment(&last_word(&out)))
                    || (next == '[' && out.strip_suffix(':').is_some_and(|s| is_segment(&last_word(s))));
                if drop {
                    continue;
                }
            }
            _ => {}
        }
        out.push(c);
    }
    out
}

/// `indent`: spaces in front of instructions. Every line stays on its number.
pub fn format(src: &str, indent: usize) -> String {
    let mut lines = Vec::new();
    let mut crs = Vec::new();
    let names = Names::new(src);
    let mut regions = Regions::default();
    for raw in src.split('\n') {
        let cr = raw.ends_with('\r');
        crs.push(cr);
        let raw = if cr { &raw[..raw.len() - 1] } else { raw };
        if regions.raw(raw) {
            lines.push(Line::Raw(raw.to_string()));
            continue;
        }
        let code = strip_comments(raw);
        // `#start=...#` and half-typed strings.
        let Some(clean) = squash(code.trim()) else {
            lines.push(Line::Raw(raw.trim_end().to_string()));
            continue;
        };
        let clean = tighten(&names.write(&clean));
        let mut comment = raw[code.len()..].trim_end().to_string();
        if comment[1.min(comment.len())..].starts_with(char::is_alphanumeric) {
            comment.insert(1, ' ');
        }
        let comment_column = width(code, indent);
        if clean.is_empty() {
            lines.push(if comment.is_empty() {
                Line::Raw(String::new())
            } else {
                Line::Comment { text: comment, column: comment_column }
            });
            continue;
        }
        lines.push(Line::Code { code: split_code(&clean, indent), comment, comment_column });
    }

    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        // A block ends at an empty or untouched line.
        let end = (i..lines.len()).find(|&j| matches!(lines[j], Line::Raw(_))).unwrap_or(lines.len());
        format_block(&lines[i..end], indent, &mut out);
        if let Some(Line::Raw(text)) = lines.get(end) {
            out.push(text.clone());
        }
        i = end + 1;
    }
    let mut result = String::with_capacity(src.len() + src.len() / 4);
    for (n, (line, cr)) in out.iter().zip(crs).enumerate() {
        if n > 0 {
            result.push('\n');
        }
        result.push_str(line);
        if cr {
            result.push('\r');
        }
    }
    result
}

fn format_block(block: &[Line], indent: usize, out: &mut Vec<String>) {
    let mut codes: Vec<String> = Vec::with_capacity(block.len());
    let mut i = 0;
    while i < block.len() {
        let mut end = i;
        let mut name_width = 0;
        let mut op_width = 0;
        let mut constants = None;
        while let Some(Line::Code { code: Code::Data { name, op, .. }, .. }) = block.get(end) {
            // Constants and variables do not share columns.
            let constant = !op.to_ascii_uppercase().starts_with('D');
            if *constants.get_or_insert(constant) != constant {
                break;
            }
            name_width = name_width.max(name.chars().count());
            op_width = op_width.max(op.len());
            end += 1;
        }
        for line in &block[i..end] {
            if let Line::Code { code: Code::Data { name, op, rest }, .. } = line {
                let column = if name_width == 0 { indent } else { name_width + 1 };
                codes.push(format!("{name:column$}{op:op_width$} {rest}").trim_end().to_string());
            }
        }
        match block.get(end) {
            Some(Line::Code { code: Code::Done(text), .. }) => codes.push(text.clone()),
            Some(Line::Comment { .. }) => codes.push(String::new()),
            _ => end -= 1,
        }
        end += 1;
        i = end;
    }

    let column = block
        .iter()
        .zip(&codes)
        .filter(|(l, _)| matches!(l, Line::Code { comment, .. } if !comment.is_empty()))
        .map(|(_, c)| c.chars().count() + 2)
        .filter(|&w| w <= MAX_COMMENT_COLUMN)
        .max()
        .unwrap_or(0);
    // Column of the trailing comment above, before and after: a comment may go on below it.
    let mut above: Option<(usize, usize)> = None;
    // A comment of its own stands where the code below it starts.
    let mut starts = vec![None; block.len()];
    for i in (0..block.len()).rev() {
        starts[i] = match &block[i] {
            Line::Comment { .. } => starts.get(i + 1).copied().flatten(),
            _ => Some(codes[i].chars().take_while(|c| *c == ' ').count().min(indent)),
        };
    }
    for ((line, code), start) in block.iter().zip(codes).zip(starts) {
        match line {
            Line::Comment { text, column: was } => {
                let at = match above {
                    Some((before, after)) if before == *was => after,
                    _ => {
                        above = None;
                        start.unwrap_or(if *was == 0 { 0 } else { indent })
                    }
                };
                out.push(format!("{:at$}{text}", ""));
            }
            Line::Code { comment, comment_column, .. } => {
                if comment.is_empty() {
                    above = None;
                    out.push(code);
                } else {
                    let at = column.max(code.chars().count() + 2);
                    above = Some((*comment_column, at));
                    out.push(format!("{code:at$}{comment}"));
                }
            }
            Line::Raw(_) => unreachable!("blocks end at raw lines"),
        }
    }
}

fn split_code(clean: &str, indent: usize) -> Code {
    let first = word(clean);
    let rest = clean[first.len()..].trim_start();
    if first.is_empty() || first.starts_with('.') {
        return Code::Done(clean.to_string());
    }
    let is = |list: &[&str], w: &str| list.iter().any(|x| x.eq_ignore_ascii_case(w));
    // `label:`, but not the segment in `es: mov ...`.
    if let Some(after) = rest.strip_prefix(':').filter(|_| !is_segment(first)) {
        let after = after.trim_start();
        if after.is_empty() {
            return Code::Done(format!("{first}:"));
        }
        let label = format!("{first}: ");
        return Code::Done(format!("{label:indent$}{}", instruction(after)));
    }
    let second = word(rest);
    if is(DATA, first) {
        return Code::Data { name: String::new(), op: first.into(), rest: rest.into() };
    }
    if is(DATA, second) || second.eq_ignore_ascii_case("EQU") {
        return Code::Data { name: first.into(), op: second.into(), rest: rest[second.len()..].trim_start().into() };
    }
    if let Some(value) = rest.strip_prefix('=') {
        return Code::Data { name: first.into(), op: "=".into(), rest: value.trim_start().into() };
    }
    if is(TO_MARGIN, first) || is(AFTER_NAME, second) || first.to_ascii_uppercase().starts_with("DEFINE_") {
        return Code::Done(clean.to_string());
    }
    Code::Done(format!("{:indent$}{}", "", instruction(clean)))
}

fn instruction(text: &str) -> String {
    let mut head = word(text).len();
    if PREFIXES.iter().any(|p| p.eq_ignore_ascii_case(&text[..head])) {
        let next = text[head..].trim_start();
        head = text.len() - next.len() + word(next).len();
    }
    let rest = text[head..].trim_start();
    // Things like `es:mov` or `[bx]` have no mnemonic to align after.
    if head == 0 || rest.is_empty() || rest.starts_with(':') {
        return text.to_string();
    }
    format!("{:MNEMONIC_WIDTH$}{rest}", format!("{} ", &text[..head]))
}

fn word(text: &str) -> &str {
    let end =
        text.char_indices().find(|&(i, c)| !(is_ident_cont(c) || (c == '.' && i == 0))).map_or(text.len(), |(i, _)| i);
    &text[..end]
}

/// One space between words and after commas. `None` if a string is not closed or the line holds
/// a `#...#` directive.
fn squash(code: &str) -> Option<String> {
    let mut out = String::with_capacity(code.len() + 8);
    let mut quote = None;
    let mut space = false;
    for c in code.chars() {
        if let Some(q) = quote {
            out.push(c);
            if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '#' => return None,
            ' ' | '\t' => {
                space = true;
                continue;
            }
            ',' => {
                out.push(',');
                space = true;
                continue;
            }
            '\'' | '"' => quote = Some(c),
            _ => {}
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(c);
    }
    quote.is_none().then_some(out)
}

/// Columns a text takes when a tab goes to the next multiple of `tab`.
fn width(text: &str, tab: usize) -> usize {
    text.chars().fold(0, |w, c| if c == '\t' { w + tab.max(1) - w % tab.max(1) } else { w + 1 })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembler::assemble;

    #[test]
    fn aligns_code_data_and_comments() {
        let src = "\
 org  100h
;a  comment ,  kept
start:mov ax,5;first
\tadd   ax , bx ; second
                ; goes on
   ; alone
      rep   movsb
again:
jmp  again

x db 5,6 ,'a , b  ; c' ; text
longer   dw 1 dup(0)
 db 7
size=3
f  PROC
ret
f  endp   \t
";
        let want = "\
org 100h
; a  comment ,  kept
start: mov     ax, 5  ; first
    add     ax, bx    ; second
                      ; goes on
    ; alone
    rep movsb
again:
    jmp     again

x      db 5, 6, 'a , b  ; c'  ; text
longer dw 1 dup(0)
       db 7
size = 3
f proc
    ret
f endp
";
        // `; goes on` starts in the column of the comment above it.
        let src = src.replace("                ; goes on", "                  ; goes on");
        assert_eq!(format(&src, 4), want);
        assert_eq!(format(want, 4), want);
    }

    #[test]
    fn tidies_a_messy_program() {
        let src = "


ORG 100h
Basla:MOV Ax,5
 mov  es : [ di + 2 ] ,al
Call TOPLA


ret
;adds
;two numbers
Topla PROC
a:b: add aX,bx;sum
;harf
 mov dl , 'A  b'
cmp Sayi,0AH
jne BASLA
ret
topla ENDP
;veri
sayi DB 3 DUP ( 0 ) , 'Mov  AX'

";
        let want = "\
org 100h
Basla:
    mov     ax, 5
    mov     es:[di+2], al
    call    Topla

    ret

; adds
; two numbers
Topla proc
a:
b:
    add     ax, bx  ; sum
    ; harf
    mov     dl, 'A  b'
    cmp     sayi, 0AH
    jne     Basla
    ret
Topla endp

; veri
sayi db 3 dup(0), 'Mov  AX'
";
        assert_eq!(join(&tidy(src, 4)), want);
        assert_eq!(join(&tidy(want, 4)), want);
        assert_eq!(assemble(src).binary, assemble(want).binary);
        let upper = join(&tidy("ORG 100H\nMOV AX,[BX]\nmov bl,1\nRET", 4));
        assert_eq!(upper, "ORG 100H\n    MOV     AX, [BX]\n    MOV     BL, 1\n    RET");
        // Blocks that touch or enclose each other.
        let nested = "code segment\nf proc\nret\nf endp\ncode ends\nend f\n\n\nleft  alone";
        assert_eq!(
            join(&tidy(nested, 4)),
            "code segment\nf proc\n    ret\nf endp\ncode ends\n\nend f\n\n\nleft  alone"
        );
        assert_eq!(join(&tidy("a: ret\r\n\r\n\r\nnop\r\n", 4)), "a:\r\n    ret\r\n\r\n    nop\r\n");
        assert_eq!(join(&tidy("\n\n", 4)), "\n\n");
    }

    #[test]
    fn leaves_special_lines_alone() {
        for src in [
            "#start=led.exe#   x\n",
            "comment *\n  any   text , here\n  end *\n",
            "end start\n   anything   after  ,it\n",
            "mov al, 'x\n",
            "",
            "\n\n",
            "title it's  a   name",
        ] {
            assert_eq!(format(src, 4), src);
        }
    }

    #[test]
    fn keeps_line_endings() {
        assert_eq!(format("ret  \r\n nop\r\n\r\nhlt\n", 4), "    ret\r\n    nop\r\n\r\n    hlt\n");
    }

    #[test]
    fn same_bytes_and_stable() {
        for src in [
            "include 'emu8086.inc'\norg 100h\nprint 'a  ,  b'\ngotoxy 3,4\nret\nend",
            "m macro a,b\nlocal l\nl: mov ax,a\nadd ax,b\nendm\norg 100h\nm 1,<2>\nm  bx , cx\nret",
            "data segment\nx dw 5,6\nends\ncode segment\ns: mov ax,data\nmov ds,ax\nmov ax,es:[di]\nmov bx,x[2]\nes: mov al,[si]\nmov ax,4c00h\nint 21h\nends\nend s",
            "org 100h\njmp short  $+2\nmov  byte  ptr [ bx + si ] , ';'\ndb 'it''s' , \"q\"\nx equ <5>\nret",
        ] {
            let done = format(src, 4);
            let (a, b) = (assemble(src), assemble(&done));
            assert_eq!((a.ok, &a.binary), (b.ok, &b.binary), "{src}\n---\n{done}");
            assert_eq!(format(&done, 4), done);
        }
    }
}

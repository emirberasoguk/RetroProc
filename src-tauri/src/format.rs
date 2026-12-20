//! Source formatter: instructions, operands and trailing comments in columns.
//!
//! Only whitespace changes, and only outside strings and comments, so the program assembles to
//! the same bytes. Lines are never added, removed or joined: line numbers stay valid.

use crate::assembler::lexer::{is_ident_cont, strip_comments};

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
    Comment { text: String, column: usize },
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

/// `indent`: spaces in front of instructions.
pub fn format(src: &str, indent: usize) -> String {
    let mut lines = Vec::new();
    let mut crs = Vec::new();
    let mut block_comment: Option<char> = None;
    let mut ended = false;
    for raw in src.split('\n') {
        let cr = raw.ends_with('\r');
        crs.push(cr);
        let raw = if cr { &raw[..raw.len() - 1] } else { raw };
        if ended {
            lines.push(Line::Raw(raw.to_string()));
            continue;
        }
        if let Some(d) = block_comment {
            if raw.contains(d) {
                block_comment = None;
            }
            lines.push(Line::Raw(raw.to_string()));
            continue;
        }
        let code = strip_comments(raw);
        let first = code.trim_start();
        if first.get(..7).is_some_and(|w| w.eq_ignore_ascii_case("COMMENT")) && first[7..].starts_with([' ', '\t']) {
            let rest = first[7..].trim_start();
            if let Some(d) = rest.chars().next() {
                if !rest[d.len_utf8()..].contains(d) {
                    block_comment = Some(d);
                }
            }
            lines.push(Line::Raw(raw.to_string()));
            continue;
        }
        // `#start=...#` and half-typed strings.
        let Some(clean) = squash(code.trim()) else {
            lines.push(Line::Raw(raw.trim_end().to_string()));
            continue;
        };
        let comment = raw[code.len()..].trim_end().to_string();
        let comment_column = width(code, indent);
        if clean.is_empty() {
            lines.push(if comment.is_empty() {
                Line::Raw(String::new())
            } else {
                Line::Comment {
                    text: comment,
                    column: comment_column,
                }
            });
            continue;
        }
        ended = word(&clean).eq_ignore_ascii_case("END") && !clean[3..].trim_start().starts_with(':');
        lines.push(Line::Code {
            code: split_code(&clean, indent),
            comment,
            comment_column,
        });
    }

    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0;
    while i < lines.len() {
        // A block ends at an empty or untouched line.
        let end = (i..lines.len())
            .find(|&j| matches!(lines[j], Line::Raw(_)))
            .unwrap_or(lines.len());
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
        while let Some(Line::Code {
            code: Code::Data { name, op, .. },
            ..
        }) = block.get(end)
        {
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
            if let Line::Code {
                code: Code::Data { name, op, rest },
                ..
            } = line
            {
                let column = if name_width == 0 { indent } else { name_width + 1 };
                codes.push(format!("{name:column$}{op:op_width$} {rest}").trim_end().to_string());
            }
        }
        match block.get(end) {
            Some(Line::Code {
                code: Code::Done(text), ..
            }) => codes.push(text.clone()),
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
    for (line, code) in block.iter().zip(codes) {
        match line {
            Line::Comment { text, column: was } => {
                let at = match above {
                    Some((before, after)) if before == *was => after,
                    _ => {
                        above = None;
                        if *was == 0 {
                            0
                        } else {
                            indent
                        }
                    }
                };
                out.push(format!("{:at$}{text}", ""));
            }
            Line::Code {
                comment,
                comment_column,
                ..
            } => {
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
    if let Some(after) = rest.strip_prefix(':').filter(|_| !is(&["CS", "DS", "ES", "SS"], first)) {
        let after = after.trim_start();
        if after.is_empty() {
            return Code::Done(format!("{first}:"));
        }
        let label = format!("{first}: ");
        return Code::Done(format!("{label:indent$}{}", instruction(after)));
    }
    let second = word(rest);
    if is(DATA, first) {
        return Code::Data {
            name: String::new(),
            op: first.into(),
            rest: rest.into(),
        };
    }
    if is(DATA, second) || second.eq_ignore_ascii_case("EQU") {
        return Code::Data {
            name: first.into(),
            op: second.into(),
            rest: rest[second.len()..].trim_start().into(),
        };
    }
    if let Some(value) = rest.strip_prefix('=') {
        return Code::Data {
            name: first.into(),
            op: "=".into(),
            rest: value.trim_start().into(),
        };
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
    let end = text
        .char_indices()
        .find(|&(i, c)| !(is_ident_cont(c) || (c == '.' && i == 0)))
        .map_or(text.len(), |(i, _)| i);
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
    text.chars().fold(0, |w, c| {
        if c == '\t' {
            w + tab.max(1) - w % tab.max(1)
        } else {
            w + 1
        }
    })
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
;a  comment ,  kept
start: mov     ax, 5  ;first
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
f PROC
    ret
f endp
";
        // `; goes on` starts in the column of the comment above it.
        let src = src.replace("                ; goes on", "                  ; goes on");
        assert_eq!(format(&src, 4), want);
        assert_eq!(format(want, 4), want);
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
        assert_eq!(
            format("ret  \r\n nop\r\n\r\nhlt\n", 4),
            "    ret\r\n    nop\r\n\r\n    hlt\n"
        );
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

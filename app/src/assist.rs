//! Help while writing: parameter forms of instructions and macros, and notes at line ends
//! (other number bases, the function behind an INT). Used by the editor and the language server.

use crate::assembler::lexer::{is_ident_cont, strip_comments, tokenize, Token, TokenKind};
use crate::knowledge::{self, Locale};
use crate::lint::Service;
use crate::types::AssemblerResult;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignatureHelp {
    /// Forms such as `MOV reg, mem`.
    pub forms: Vec<String>,
    /// Form that fits the number of operands typed so far.
    pub active_form: usize,
    /// Operand the cursor is in, from 0.
    pub active_param: usize,
    /// One sentence about the instruction; `code` marks stay in.
    pub doc: String,
}

impl SignatureHelp {
    /// Byte ranges of the parameters inside `forms[i]`.
    pub fn params(&self, i: usize) -> Vec<(usize, usize)> {
        let form = &self.forms[i];
        let Some(start) = form.find(' ').map(|p| p + 1) else { return Vec::new() };
        let mut at = start;
        form[start..]
            .split(", ")
            .map(|p| {
                let range = (at, at + p.len());
                at += p.len() + 2;
                range
            })
            .collect()
    }
}

const FORMS: &[(&[&str], &[&str])] = &[
    (
        &["MOV"],
        &[
            "reg, reg",
            "reg, mem",
            "mem, reg",
            "reg, number",
            "mem, number",
            "sreg, reg16",
            "sreg, mem16",
            "reg16, sreg",
            "mem16, sreg",
        ],
    ),
    (
        &["ADD", "ADC", "SUB", "SBB", "CMP", "AND", "OR", "XOR", "TEST"],
        &["reg, reg", "reg, mem", "mem, reg", "reg, number", "mem, number"],
    ),
    (&["XCHG"], &["reg, reg", "reg, mem", "mem, reg"]),
    (&["LEA", "LDS", "LES"], &["reg16, mem"]),
    (&["SHL", "SAL", "SHR", "SAR", "ROL", "ROR", "RCL", "RCR"], &["reg, number", "reg, CL", "mem, number", "mem, CL"]),
    (&["MUL", "IMUL", "DIV", "IDIV", "INC", "DEC", "NEG", "NOT"], &["reg", "mem"]),
    (&["PUSH"], &["reg16", "sreg", "mem16", "number"]),
    (&["POP"], &["reg16", "sreg", "mem16"]),
    (&["JMP", "CALL"], &["label", "reg16", "mem16", "segment:offset"]),
    (&["INT"], &["number"]),
    (&["IN"], &["AL, port", "AX, port", "AL, DX", "AX, DX"]),
    (&["OUT"], &["port, AL", "port, AX", "DX, AL", "DX, AX"]),
    (&["RET", "RETF"], &["", "number"]),
    (&["REP"], &["MOVSB", "MOVSW", "STOSB", "STOSW", "LODSB", "LODSW"]),
    (&["REPE", "REPZ", "REPNE", "REPNZ"], &["CMPSB", "CMPSW", "SCASB", "SCASW"]),
    (&["ORG"], &["offset"]),
    (&["INCLUDE"], &["'emu8086.inc'"]),
    (&["PRINT"], &["'text'"]),
    (&["PRINTN"], &["'text'"]),
    (&["PUTC"], &["char"]),
    (&["GOTOXY"], &["column, row"]),
];

/// Parameter help for the statement before the cursor. `before` is the line up to the cursor.
pub fn signature_at(src: &str, before: &str, locale: Locale) -> Option<SignatureHelp> {
    let code = strip_comments(before);
    if code.len() != before.len() {
        return None;
    }
    let mut stmt = code.trim_start();
    // Labels and segment prefixes in front.
    loop {
        let w = word(stmt);
        match stmt[w.len()..].trim_start().strip_prefix(':') {
            Some(rest) if !w.is_empty() => stmt = rest.trim_start(),
            _ => break,
        }
    }
    let name = word(stmt);
    let args = &stmt[name.len()..];
    if name.is_empty() || !args.starts_with([' ', '\t']) {
        return None;
    }
    let up = name.to_ascii_uppercase();
    let params: Vec<String> = if let Some((_, forms)) = FORMS.iter().find(|(n, _)| n.contains(&up.as_str())) {
        forms.iter().map(|f| f.to_string()).collect()
    } else if knowledge::is_jump(&up) {
        vec!["label".into()]
    } else {
        vec![macro_params(src, &up)?]
    };
    let active_param = commas(args);
    let count = |p: &String| if p.is_empty() { 0 } else { p.matches(", ").count() + 1 };
    let mut doc = knowledge::plain_doc(&up, locale).unwrap_or_default().to_string();
    // `INT 21h` with the cursor behind it, `CALL print_num`: say what is called.
    let arg = args.trim();
    if up == "INT" {
        if let Some(text) = number(arg).and_then(|n| knowledge::lookup_interrupt(n as u8, locale)) {
            doc = text.to_string();
        }
    } else if up == "CALL" && knowledge::is_macro(arg) {
        doc = knowledge::plain_doc(&arg.to_ascii_uppercase(), locale).unwrap_or_default().to_string();
    }
    let typed = guess_form(&params, arg);
    Some(SignatureHelp {
        active_form: typed.or_else(|| params.iter().position(|p| count(p) > active_param)).unwrap_or(0),
        active_param,
        forms: params.into_iter().map(|p| format!("{up} {p}").trim_end().to_string()).collect(),
        doc,
    })
}

/// The form whose first operand has the kind that was typed.
fn guess_form(forms: &[String], args: &str) -> Option<usize> {
    let first = args.split(',').next()?.trim().to_ascii_uppercase();
    let kind: &[&str] = match first.as_str() {
        "" => return None,
        "CS" | "DS" | "ES" | "SS" => &["sreg"],
        "AL" | "AX" | "DX" if forms.iter().any(|f| f.starts_with(&format!("{first},"))) => &[first.as_str()],
        _ if knowledge::is_register(&first) => &["reg"],
        _ if first.contains('[') => &["mem"],
        _ if first.starts_with(|c: char| c.is_ascii_digit()) => &["number", "port"],
        _ => return None,
    };
    let rest = args.split_once(',').map(|(_, r)| r.trim()).unwrap_or("");
    let second: Option<&str> = match rest.to_ascii_uppercase().as_str() {
        "" => None,
        "CS" | "DS" | "ES" | "SS" => Some("sreg"),
        r if knowledge::is_register(r) => Some("reg"),
        r if r.contains('[') => Some("mem"),
        r if r.starts_with(|c: char| c.is_ascii_digit() || c == '\'' || c == '-') => Some("number"),
        _ => None,
    };
    let fits = |f: &String, second: Option<&str>| {
        let (a, b) = f.split_once(", ").unwrap_or((f, ""));
        kind.iter().any(|k| a.starts_with(k)) && second.is_none_or(|s| b.starts_with(s))
    };
    forms.iter().position(|f| fits(f, second)).or_else(|| forms.iter().position(|f| fits(f, None)))
}

/// Parameters of a macro defined in the program.
fn macro_params(src: &str, upper_name: &str) -> Option<String> {
    src.lines().find_map(|line| {
        let line = line.trim_start();
        let name = word(line);
        if !name.eq_ignore_ascii_case(upper_name) {
            return None;
        }
        let rest = strip_comments(line[name.len()..].trim_start());
        let kw = word(rest);
        kw.eq_ignore_ascii_case("MACRO")
            .then(|| rest[kw.len()..].split(',').map(str::trim).collect::<Vec<_>>().join(", "))
    })
}

fn commas(args: &str) -> usize {
    let (mut quote, mut depth, mut n) = (None, 0, 0);
    for c in args.chars() {
        match (quote, c) {
            (Some(q), _) => {
                if c == q {
                    quote = None;
                }
            }
            (None, '\'' | '"') => quote = Some(c),
            (None, '(' | '[' | '<') => depth += 1,
            (None, ')' | ']' | '>') => depth -= 1,
            (None, ',') if depth <= 0 => n += 1,
            _ => {}
        }
    }
    n
}

fn word(text: &str) -> &str {
    &text[..text.find(|c| !is_ident_cont(c)).unwrap_or(text.len())]
}

fn number(text: &str) -> Option<i64> {
    match tokenize(text, 10).as_slice() {
        [Token { kind: TokenKind::Number, num_value, .. }] => *num_value,
        _ => None,
    }
}

/// Notes to show behind lines, as (1-based line, text). Nothing is written into the program.
pub fn line_hints(src: &str, services: &[Service], locale: Locale) -> Vec<(usize, String)> {
    let mut out = Vec::new();
    for (i, raw) in src.lines().enumerate() {
        let code = strip_comments(raw);
        let mut parts: Vec<String> = Vec::new();
        for s in &services[services.partition_point(|s| s.line < i + 1)..] {
            if s.line != i + 1 {
                break;
            }
            if let Some(text) = knowledge::lookup_service(s.int, s.ah, locale) {
                parts.push(format!("AH={:02X}h: {text}", s.ah));
            }
        }
        if parts.is_empty() && code.bytes().any(|b| b.is_ascii_digit()) && !code.contains('#') {
            let toks = tokenize(code, 10);
            let is_int = toks.iter().any(|t| t.upper == "INT" || t.upper == "ORG" || t.upper == "RADIX");
            let numbers: Vec<_> = toks.iter().filter(|t| t.kind == TokenKind::Number).collect();
            // A table of data would only get noise.
            if !is_int && numbers.len() <= 2 {
                parts.extend(numbers.iter().filter_map(|t| other_base(t)));
            }
        }
        if !parts.is_empty() {
            out.push((i + 1, parts.join(", ")));
        }
    }
    out
}

fn other_base(t: &Token) -> Option<String> {
    let v = t.num_value?;
    let decimal = t.text.bytes().all(|b| b.is_ascii_digit());
    if !(10..=0xffff_ffff).contains(&v) {
        return None;
    }
    Some(if decimal { format!("{} = {}", t.text, hex(v)) } else { format!("{} = {v}", t.text) })
}

/// `0FFh`: the way emu8086 wants it written.
fn hex(v: i64) -> String {
    let s = format!("{v:X}h");
    if s.starts_with(|c: char| c.is_ascii_alphabetic()) {
        format!("0{s}")
    } else {
        s
    }
}

/// Bytes a source line assembled to: the address of the first one and all of them in order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineBytes {
    pub offset: u16,
    pub segment: u16,
    pub bytes: Vec<u8>,
}

/// Index is the 0-based source line; lines without code or data are `None`. A macro call holds
/// the bytes of all its instructions.
pub fn bytes_per_line(asm: &AssemblerResult) -> Vec<Option<LineBytes>> {
    let mut out: Vec<Option<LineBytes>> = Vec::new();
    for e in asm.listing.iter().filter(|e| e.line > 0 && !e.bytes.is_empty()) {
        if out.len() < e.line {
            out.resize(e.line, None);
        }
        out[e.line - 1]
            .get_or_insert_with(|| LineBytes { offset: e.offset, segment: e.segment, bytes: Vec::new() })
            .bytes
            .extend_from_slice(&e.bytes);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembler::assemble;

    fn sig(before: &str) -> Option<(String, usize)> {
        let s = signature_at("add3 macro a, b , c ; x\nendm\n", before, Locale::En)?;
        Some((s.forms[s.active_form].clone(), s.active_param))
    }

    #[test]
    fn signatures_follow_the_typed_operands() {
        let want = |f: &str, p| Some((f.to_string(), p));
        assert_eq!(sig("mov "), want("MOV reg, reg", 0));
        assert_eq!(sig("start: MOV ax, "), want("MOV reg, reg", 1));
        assert_eq!(sig("mov [bx], "), want("MOV mem, reg", 1));
        assert_eq!(sig("mov ds, "), want("MOV sreg, reg16", 1));
        assert_eq!(sig("mov cx, 5"), want("MOV reg, number", 1));
        assert_eq!(sig("out 4, "), want("OUT port, AL", 1));
        assert_eq!(sig("in ax, "), want("IN AX, port", 1));
        assert_eq!(sig("jne "), want("JNE label", 0));
        assert_eq!(sig("gotoxy 5, "), want("GOTOXY column, row", 1));
        assert_eq!(sig("add3 1, ',', "), want("ADD3 a, b, c", 2));
        for none in ["mov", "", "x db ", "mov ax, 1 ; ", "foo ", "  "] {
            assert_eq!(sig(none), None, "{none}");
        }
        let s = signature_at("", "int 21h", Locale::Tr).unwrap();
        assert!(s.doc.contains("DOS"), "{}", s.doc);
        assert_eq!(s.params(0), [(4, 10)]);
    }

    #[test]
    fn every_form_has_a_doc() {
        for (names, _) in FORMS {
            for n in *names {
                for l in [Locale::En, Locale::Tr] {
                    assert!(knowledge::plain_doc(n, l).is_some(), "{n}");
                }
            }
        }
    }

    #[test]
    fn hints_show_the_other_base_and_the_function() {
        let src =
            "org 100h\nmov ax, 408\nmov bx, 0A0h ; 99\nmov cx, 5\nmov ah, 2\nint 21h\nx db 10, 20, 30\nmov dl, '9'";
        let asm = assemble(src);
        let hints = line_hints(src, &crate::lint::analyze(src, &asm).services, Locale::En);
        assert_eq!(hints[0], (2, "408 = 198h".into()));
        assert_eq!(hints[1], (3, "0A0h = 160".into()));
        assert_eq!(hints[2].0, 6);
        assert!(hints[2].1.starts_with("AH=02h: "));
        assert_eq!(hints.len(), 3);
        assert_eq!((hex(255), hex(16)), ("0FFh".into(), "10h".into()));
    }

    #[test]
    fn bytes_of_lines_and_macro_calls() {
        let src = "m macro\nnop\nnop\nendm\norg 100h\nmov ax, 1\nm\nret\nx db 1,2";
        let b = bytes_per_line(&assemble(src));
        assert_eq!(b[4], None);
        assert_eq!(
            b[5],
            Some(LineBytes { offset: 0x100, segment: b[5].as_ref().unwrap().segment, bytes: vec![0xB8, 1, 0] })
        );
        assert_eq!(b[6].as_ref().unwrap().bytes, [0x90, 0x90]);
        assert_eq!(b[8].as_ref().unwrap().bytes, [1, 2]);
    }
}

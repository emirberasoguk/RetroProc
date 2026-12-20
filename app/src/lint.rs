//! Warnings for typical student mistakes in programs that assemble: missing RET, unbalanced
//! PUSH/POP, INT 21h without AH and the like. Shared by the editor and the language server.
//!
//! Every rule follows the possible paths through the program (macros expanded) and only speaks
//! up when the mistake is certain on them; anything unknown, such as an indirect jump, silences it.

use std::collections::HashMap;

use crate::assembler::lexer::{split_top_level_commas, tokenize, Token, TokenKind};
use crate::assembler::preprocessor::{preprocess, PreprocessedLine};
use crate::types::{AssemblerResult, OutputFormat, SymbolEntry, VarFormatHint};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lint {
    /// 1-based source line.
    pub line: usize,
    /// Stable name of the rule, such as `missing-ret`.
    pub code: &'static str,
    /// English message with `{}` for each argument; also the translation key.
    pub key: &'static str,
    pub args: Vec<String>,
}

impl Lint {
    /// The message in the current interface language.
    pub fn message(&self) -> String {
        let args: Vec<&str> = self.args.iter().map(String::as_str).collect();
        crate::i18n::tf(self.key, &args)
    }
}

/// An INT whose function number in AH is the same on every path.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Service {
    pub line: usize,
    pub int: u8,
    pub ah: u8,
}

#[derive(Debug, Clone, Default)]
pub struct Analysis {
    pub lints: Vec<Lint>,
    pub services: Vec<Service>,
}

/// `asm` must be the result of assembling `src`.
pub fn lint(src: &str, asm: &AssemblerResult) -> Vec<Lint> {
    analyze(src, asm).lints
}

/// `asm` must be the result of assembling `src`.
pub fn analyze(src: &str, asm: &AssemblerResult) -> Analysis {
    let lines = preprocess(src).lines;
    let mut found = Analysis::default();
    inc_rules(&lines, &mut found.lints);
    // Half-written programs give misleading paths; the assembler's own errors come first.
    if asm.ok {
        if let Some(prog) = Prog::new(&lines, asm) {
            prog.check(&mut found);
        }
    }
    found.lints.sort_by_key(|l| l.line);
    found.lints.dedup_by(|a, b| a.line == b.line && a.code == b.code);
    // Code shared by two procedures may run with different functions.
    found.services.sort_by_key(|s| (s.line, s.int, s.ah));
    found.services.dedup();
    let lines: Vec<usize> = found.services.iter().map(|s| s.line).collect();
    found.services.retain(|s| {
        lines.iter().skip(lines.partition_point(|&l| l < s.line)).take_while(|&&l| l == s.line).count() == 1
    });
    found
}

// ---- emu8086.inc ----

const INC_MACROS: &[&str] = &["PRINT", "PRINTN", "PUTC", "GOTOXY", "CURSOROFF", "CURSORON"];
const INC_PROCS: &[&str] =
    &["PRINT_STRING", "PTHIS", "GET_STRING", "CLEAR_SCREEN", "SCAN_NUM", "PRINT_NUM", "PRINT_NUM_UNS"];

/// These look at unresolved names, so they also work on programs that do not assemble.
fn inc_rules(lines: &[PreprocessedLine], out: &mut Vec<Lint>) {
    let has_inc = lines.iter().any(|l| l.from_include) || lines.iter().any(|l| is_inc_line(&l.source));
    let words: Vec<(usize, Vec<String>)> = lines
        .iter()
        .filter(|l| !l.clean.is_empty())
        .map(|l| {
            (l.line_num, l.clean.replace(':', " : ").split_whitespace().take(3).map(str::to_ascii_uppercase).collect())
        })
        .collect();
    let defined = |name: &str| words.iter().any(|(_, w)| w[0] == name && (w.len() == 1 || w[1] != "EQU"));
    let mut told_inc = false;
    for (line, w) in &words {
        // Macros that are known were already replaced by their lines, so a name left over is unknown.
        let name = w[0].as_str();
        let unknown =
            INC_MACROS.contains(&name) || name.strip_prefix("DEFINE_").is_some_and(|p| INC_PROCS.contains(&p));
        if unknown
            && !has_inc
            && !told_inc
            && w.get(1).is_none_or(|x| !matches!(x.as_str(), ":" | "PROC" | "DB" | "DW" | "EQU"))
        {
            told_inc = true;
            out.push(Lint {
                line: *line,
                code: "missing-include",
                key: "{} comes from emu8086.inc: put include 'emu8086.inc' at the top",
                args: vec![name.into()],
            });
        }
        if name == "CALL" {
            if let Some(p) = w.get(1).filter(|p| INC_PROCS.contains(&p.as_str()) && !defined(p)) {
                out.push(Lint {
                    line: *line,
                    code: "missing-define",
                    key: "CALL {} needs the line DEFINE_{} before END",
                    args: vec![p.clone(), p.clone()],
                });
            }
        }
    }
}

fn is_inc_line(source: &str) -> bool {
    let up = source.trim().to_ascii_uppercase();
    up.starts_with("INCLUDE") && up.contains("EMU8086.INC")
}

// ---- The program as a list of nodes ----

#[derive(Debug, Clone, PartialEq)]
enum Kind {
    Ins,
    /// `named` data or text is certainly not code; other DB lines may be hand-written opcodes.
    Data {
        certain: bool,
    },
    Proc(String),
    Endp(String),
    /// Segment borders: execution never goes on past them.
    Border,
    /// `.DATA` in a COM program assembles to a jump to `.CODE`.
    JumpToCode,
    Exit,
}

struct Node {
    line: usize,
    /// Written by the user, not expanded from a macro or an include file.
    user: bool,
    /// Part of emu8086.inc.
    inc: bool,
    kind: Kind,
    mnem: String,
    ops: Vec<Vec<Token>>,
    rep: bool,
    /// CS:, ES: or SS: in front of the instruction.
    seg_prefix: bool,
    /// In a PROC declared FAR.
    far: bool,
}

const AH: u8 = 1;
const AL: u8 = 2;
const CX: u8 = 4;
const DX: u8 = 8;
const ALL: u8 = AH | AL | CX | DX;

const JUMPS: &[&str] = &[
    "JE", "JZ", "JNE", "JNZ", "JL", "JNGE", "JLE", "JNG", "JG", "JNLE", "JGE", "JNL", "JB", "JNAE", "JC", "JBE", "JNA",
    "JA", "JNBE", "JAE", "JNB", "JNC", "JS", "JNS", "JO", "JNO", "JP", "JPE", "JNP", "JPO", "JCXZ", "LOOP", "LOOPE",
    "LOOPZ", "LOOPNE", "LOOPNZ",
];
/// Instructions that change no general register this linter tracks.
const HARMLESS: &[&str] = &[
    "CMP", "TEST", "PUSH", "PUSHF", "POPF", "PUSHA", "OUT", "NOP", "CLC", "STC", "CMC", "CLD", "STD", "CLI", "STI",
    "SAHF", "INTO", "WAIT", "MOVSB", "MOVSW", "STOSB", "STOSW", "CMPSB", "CMPSW", "SCASB", "SCASW", "LOCK",
];
const TO_FIRST: &[&str] = &[
    "MOV", "ADD", "ADC", "SUB", "SBB", "AND", "OR", "XOR", "NOT", "NEG", "INC", "DEC", "SHL", "SAL", "SHR", "SAR",
    "ROL", "ROR", "RCL", "RCR", "LEA", "LDS", "LES", "POP", "IN",
];

impl Node {
    fn op(&self, i: usize) -> &[Token] {
        self.ops.get(i).map_or(&[], Vec::as_slice)
    }

    /// The only token of an operand, upper case.
    fn word(&self, i: usize) -> &str {
        match self.op(i) {
            [t] if t.kind != TokenKind::String => &t.upper,
            _ => "",
        }
    }

    fn is_ret(&self) -> bool {
        matches!(self.mnem.as_str(), "RET" | "RETN" | "RETF")
    }

    /// Label a jump or call goes to; `None` for registers, memory and `$+3`.
    fn target(&self) -> Option<&str> {
        let op = self.op(0);
        let skip = op.iter().take_while(|t| matches!(t.upper.as_str(), "SHORT" | "NEAR" | "FAR" | "PTR")).count();
        match &op[skip..] {
            [t] if t.kind == TokenKind::Ident => Some(&t.upper),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Val {
    /// Never written since the program started.
    Unset,
    Const(u16),
    Any,
}

impl Val {
    fn join(self, o: Val) -> Val {
        if self == o {
            self
        } else {
            Val::Any
        }
    }
}

/// Whether the registers still hold the result of a DIV. A remainder nobody looks at is usually
/// zero by design, as in 10000 / 10 / 10, so only a used one counts as forgotten.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
enum Div {
    No,
    Result,
    RemainderUsed,
}

/// What is known before an instruction, on every path that reaches it.
#[derive(Clone, PartialEq, Debug)]
struct St {
    /// Words pushed since the procedure was entered.
    depth: Option<i32>,
    last_pop: Option<bool>,
    ah: Val,
    cx: Val,
    /// Index of the symbol whose address is in DX.
    dx_sym: Option<usize>,
    // The rest is true when it holds on at least one path.
    /// The return address was popped.
    popped_ret: bool,
    /// AX and DX still hold the result of a 16-bit DIV.
    div16: Div,
    /// AX still holds the result of an 8-bit DIV.
    div8: Div,
    dx_addr: bool,
    /// An INT 21h with an unknown AH may have ended the program.
    maybe_ended: bool,
}

impl St {
    fn entry(main: bool) -> Self {
        let v = if main { Val::Unset } else { Val::Any };
        St {
            depth: Some(0),
            last_pop: None,
            ah: v,
            cx: v,
            dx_sym: None,
            popped_ret: false,
            div16: Div::No,
            div8: Div::No,
            dx_addr: false,
            maybe_ended: false,
        }
    }

    fn join(&self, o: &St) -> St {
        St {
            depth: if self.depth == o.depth { self.depth } else { None },
            last_pop: if self.last_pop == o.last_pop { self.last_pop } else { None },
            ah: self.ah.join(o.ah),
            cx: self.cx.join(o.cx),
            dx_sym: if self.dx_sym == o.dx_sym { self.dx_sym } else { None },
            popped_ret: self.popped_ret || o.popped_ret,
            div16: self.div16.max(o.div16),
            div8: self.div8.max(o.div8),
            dx_addr: self.dx_addr || o.dx_addr,
            maybe_ended: self.maybe_ended || o.maybe_ended,
        }
    }

    fn written(&mut self, mask: u8) {
        if mask & AH != 0 {
            self.ah = Val::Any;
        }
        if mask & CX != 0 {
            self.cx = Val::Any;
        }
        if mask & (AH | AL) != 0 {
            self.div8 = Div::No;
            self.div16 = Div::No;
        }
        if mask & DX != 0 {
            self.div16 = Div::No;
            self.dx_addr = false;
            self.dx_sym = None;
        }
    }

    fn push(&mut self, n: i32) {
        self.depth = self.depth.map(|d| d + n);
        self.last_pop = Some(n < 0);
        if self.depth.is_none_or(|d| d < 0) && n < 0 {
            self.popped_ret = true;
        }
    }
}

/// What a CALL to a procedure does.
#[derive(Clone, Copy, PartialEq, Debug)]
struct Effect {
    returns: bool,
    /// Net words pushed, besides the return address.
    depth: Option<i32>,
    /// It works on its own return address, so text may follow the CALL (PTHIS).
    odd: bool,
}

/// Where execution goes when it simply runs on.
enum Next {
    Ins(usize),
    /// Falls out of the code; the lint to report, if it is certain.
    Falls(Option<(&'static str, &'static str, String)>),
}

struct Prog<'a> {
    asm: &'a AssemblerResult,
    nodes: Vec<Node>,
    labels: HashMap<String, usize>,
    entry: usize,
    /// Entries of procedures that are called somewhere.
    called: Vec<usize>,
    has_org: bool,
    sets_ds: bool,
    sets_es: bool,
}

const MISSING_RET: &str = "{} has no RET at the end: execution runs on into the code below it";
const NO_EXIT: &str = "The program does not end here: add RET, INT 20h or MOV AH, 4Ch / INT 21h";

impl<'a> Prog<'a> {
    /// `None` when the source uses something these rules cannot follow.
    fn new(lines: &[PreprocessedLine], asm: &'a AssemblerResult) -> Option<Self> {
        let exe = asm.format == OutputFormat::Exe;
        let mut p = Prog {
            asm,
            nodes: Vec::new(),
            labels: HashMap::new(),
            entry: 0,
            called: Vec::new(),
            has_org: false,
            sets_ds: false,
            sets_es: false,
        };
        let mut text_equs: Vec<String> = Vec::new();
        let mut radix = 10u8;
        let mut far = false;
        let mut end_label = None;
        let mut code_entry = None;

        for l in lines {
            if l.clean.is_empty() {
                continue;
            }
            let toks = tokenize(&l.clean, radix);
            let up = |i: usize| {
                toks.get(i).map_or("", |t: &Token| if t.kind == TokenKind::String { "" } else { t.upper.as_str() })
            };
            let in_far = far;
            let add = |p: &mut Prog, kind: Kind| {
                p.nodes.push(Node {
                    line: l.line_num,
                    user: !l.from_include && !l.from_macro,
                    inc: l.from_include,
                    kind,
                    mnem: String::new(),
                    ops: Vec::new(),
                    rep: false,
                    seg_prefix: false,
                    far: in_far,
                })
            };
            if up(0) == "." {
                match up(1) {
                    "RADIX" => {
                        radix = toks.get(2).and_then(|t| t.num_value).and_then(|n| u8::try_from(n).ok()).unwrap_or(10)
                    }
                    "DATA" if !exe => add(&mut p, Kind::JumpToCode),
                    "CODE" if !exe => {
                        p.labels.insert("CODE".into(), p.nodes.len());
                    }
                    "CODE" => {
                        add(&mut p, Kind::Border);
                        code_entry.get_or_insert(p.nodes.len());
                    }
                    "DATA" | "STACK" => add(&mut p, Kind::Border),
                    "STARTUP" => p.sets_ds = true,
                    "EXIT" => add(&mut p, Kind::Exit),
                    "ORG" => p.has_org = true,
                    _ => {}
                }
                continue;
            }
            match (up(0), up(1)) {
                ("END", _) => {
                    end_label = toks.get(1).map(|t| t.upper.clone());
                    break;
                }
                ("ORG", _) => {
                    p.has_org = true;
                    continue;
                }
                ("ASSUME" | "TITLE" | "PAGE" | "SUBTTL" | "EVEN" | "ALIGN", x) if x != ":" => continue,
                ("ENDS", _) | (_, "ENDS") => {
                    add(&mut p, Kind::Border);
                    continue;
                }
                ("SEGMENT", name) | (name, "SEGMENT") => {
                    let stack = name.contains("STACK") || toks.iter().any(|t| t.upper == "STACK");
                    let code = name == "CODE";
                    add(&mut p, Kind::Border);
                    if code {
                        code_entry = Some(p.nodes.len());
                    } else if !stack && code_entry.is_none() {
                        // Without END <label> the first segment with contents runs, unless one is called CODE.
                        code_entry = Some(p.nodes.len());
                    }
                    continue;
                }
                (name, "PROC") => {
                    p.labels.insert(name.into(), p.nodes.len());
                    far = toks.iter().any(|t| t.upper == "FAR");
                    add(&mut p, Kind::Proc(name.into()));
                    continue;
                }
                ("ENDP", _) | (_, "ENDP") => {
                    let name = if up(0) == "ENDP" { String::new() } else { up(0).to_string() };
                    add(&mut p, Kind::Endp(name));
                    far = false;
                    continue;
                }
                (name, "EQU" | "=") => {
                    text_equs.push(name.into());
                    continue;
                }
                (name, "LABEL") => {
                    p.labels.insert(name.into(), p.nodes.len());
                    continue;
                }
                _ => {}
            }

            let mut c = 0;
            while up(c + 1) == ":" && !is_seg(up(c)) && toks[c].kind == TokenKind::Ident {
                p.labels.insert(up(c).into(), p.nodes.len());
                c += 2;
            }
            if c >= toks.len() {
                continue;
            }
            let data_at = if is_data(up(c)) {
                Some(c)
            } else if is_data(up(c + 1)) {
                Some(c + 1)
            } else {
                None
            };
            if let Some(d) = data_at {
                let named = d > 0 || p.labels.values().any(|&i| i == p.nodes.len());
                let text = toks[d..].iter().any(|t| t.kind == TokenKind::String && t.text.len() > 1);
                add(&mut p, Kind::Data { certain: named || text });
                continue;
            }
            add(&mut p, Kind::Ins);
            let n = p.nodes.last_mut().unwrap();
            loop {
                if is_seg(up(c)) && up(c + 1) == ":" {
                    n.seg_prefix |= up(c) != "DS";
                    c += 2;
                } else if matches!(up(c), "REP" | "REPE" | "REPZ" | "REPNE" | "REPNZ" | "LOCK") {
                    n.rep |= up(c) != "LOCK";
                    c += 1;
                } else {
                    break;
                }
            }
            if c >= toks.len() {
                p.nodes.pop();
                continue;
            }
            n.mnem = up(c).to_string();
            if text_equs.contains(&n.mnem) {
                return None;
            }
            n.ops = split_top_level_commas(&toks[c + 1..]);
        }

        let label_node = |p: &Prog, l: &str| p.labels.get(l).copied();
        p.entry = match end_label.as_deref().and_then(|l| label_node(&p, l)) {
            Some(i) if exe => i,
            _ => code_entry.unwrap_or(0),
        };
        p.called = p.nodes.iter().filter(|n| n.mnem == "CALL").filter_map(|n| label_node(&p, n.target()?)).collect();
        p.called.sort_unstable();
        p.called.dedup();
        for n in &p.nodes {
            let writes = |r: &str| {
                (matches!(n.mnem.as_str(), "MOV" | "POP") && n.word(0) == r)
                    || n.mnem == ["LDS", "LES"][(r == "ES") as usize]
            };
            p.sets_ds |= writes("DS");
            p.sets_es |= writes("ES");
        }
        Some(p)
    }

    /// Value of an operand that is a number, a character or an EQU constant.
    fn constant(&self, op: &[Token]) -> Option<u16> {
        let [t] = op else { return None };
        match t.kind {
            TokenKind::Number => t.num_value.map(|v| v as u16),
            TokenKind::String if t.text.chars().count() == 1 => t.text.chars().next().map(|c| c as u16),
            TokenKind::Ident => {
                self.symbol(&t.upper).filter(|s| s.kind == "equ").and_then(|s| s.value).map(|v| v as u16)
            }
            _ => None,
        }
    }

    fn symbol(&self, name: &str) -> Option<&'a SymbolEntry> {
        self.asm.symbols.iter().find(|s| s.name == name)
    }

    /// Size in bytes of the operand of MUL or DIV.
    fn size(&self, op: &[Token]) -> Option<u8> {
        let has = |w: &str| op.iter().any(|t| t.upper == w);
        // `w.[si]` is short for WORD PTR.
        let short = |w: &str| matches!(op, [t, dot, ..] if t.upper == w && dot.kind == TokenKind::Dot);
        if has("WORD") || short("W") {
            return Some(2);
        }
        if has("BYTE") || short("B") {
            return Some(1);
        }
        if let [t] = op {
            if matches!(t.upper.as_str(), "AL" | "AH" | "BL" | "BH" | "CL" | "CH" | "DL" | "DH") {
                return Some(1);
            }
            if matches!(t.upper.as_str(), "AX" | "BX" | "CX" | "DX" | "SI" | "DI" | "BP" | "SP") {
                return Some(2);
            }
        }
        op.iter()
            .filter(|t| t.kind == TokenKind::Ident)
            .find_map(|t| self.symbol(&t.upper))
            .filter(|s| s.kind == "var")
            .map(|s| s.size)
    }

    /// Registers an instruction changes.
    fn writes(&self, n: &Node) -> u8 {
        let m = n.mnem.as_str();
        if TO_FIRST.contains(&m) {
            return reg_mask(n.word(0));
        }
        let wide = || match n.ops.first().and_then(|o| self.size(o)) {
            Some(1) => AH | AL,
            _ => AH | AL | DX,
        };
        match m {
            "XCHG" => reg_mask(n.word(0)) | reg_mask(n.word(1)),
            "MUL" | "IMUL" | "DIV" | "IDIV" => wide(),
            "CBW" | "LAHF" => AH,
            "CWD" => DX,
            "AAA" | "AAS" | "AAM" | "AAD" | "LODSW" => AH | AL,
            "DAA" | "DAS" | "LODSB" | "XLAT" | "XLATB" => AL,
            _ if HARMLESS.contains(&m) || JUMPS.contains(&m) || m.starts_with('F') => 0,
            _ => ALL,
        }
    }

    /// State after instruction `i`, when it runs on to the next one.
    fn step(&self, i: usize, s: &St, effects: &HashMap<usize, Effect>) -> St {
        let n = &self.nodes[i];
        let mut s = s.clone();
        let m = n.mnem.as_str();
        match m {
            "PUSH" | "PUSHF" => s.push(1),
            "POP" | "POPF" => s.push(-1),
            "PUSHA" => s.push(8),
            "POPA" => s.push(-8),
            "ADD" | "SUB" if n.word(0) == "SP" => match self.constant(n.op(1)) {
                Some(v) if v % 2 == 0 => s.push(if m == "SUB" { 1 } else { -1 } * (v as i16 as i32 / 2)),
                _ => s.depth = None,
            },
            _ if n.word(0) == "SP" && !matches!(m, "CMP" | "TEST") || (m == "XCHG" && n.word(1) == "SP") => {
                s.depth = None
            }
            _ => {}
        }
        match m {
            "INT" => {
                match (self.constant(n.op(0)), s.ah) {
                    (Some(0x21), Val::Const(0x01..=0x0c)) => s.written(AL),
                    // AH is kept by DOS unless the function returns something in AX.
                    (Some(0x21), Val::Const(_)) => s.written(ALL),
                    (Some(0x21), _) => {
                        s.maybe_ended = true;
                        s.written(ALL);
                    }
                    _ => s.written(ALL),
                }
                return s;
            }
            "CALL" => {
                s.written(ALL);
                let e = n.target().and_then(|t| self.labels.get(t)).and_then(|t| effects.get(t));
                s.depth = match (s.depth, e.and_then(|e| e.depth)) {
                    (Some(a), Some(b)) => Some(a + b),
                    _ => None,
                };
                return s;
            }
            _ => {}
        }
        let (div16, div8) = (s.div16, s.div8);
        s.written(self.writes(n));
        // ADD DL, '0' turns the remainder into a digit but leaves it in DX.
        let adjusts = matches!(m, "ADD" | "OR") && n.word(0) != "AL" && n.word(0) != "AX";
        let reads = |regs: &[&str]| {
            let from = if adjusts || matches!(m, "PUSH" | "CMP" | "TEST" | "XCHG" | "OUT") { 0 } else { 1 };
            n.ops.iter().skip(from).flatten().any(|t| regs.contains(&t.upper.as_str())) && n.word(0) != n.word(1)
        };
        if div16 != Div::No && (s.div16 != Div::No || adjusts) && reads(&["DX", "DL", "DH"]) {
            s.div16 = Div::RemainderUsed;
        }
        if div8 != Div::No && (s.div8 != Div::No || adjusts) && reads(&["AX", "AH"]) {
            s.div8 = Div::RemainderUsed;
        }
        if n.rep {
            s.cx = Val::Any;
        }
        match m {
            "MOV" => match (n.word(0), self.constant(n.op(1))) {
                ("AH", Some(v)) => s.ah = Val::Const(v & 0xff),
                ("AX", Some(v)) => s.ah = Val::Const(v >> 8),
                ("CX", Some(v)) => s.cx = Val::Const(v),
                _ => {}
            },
            "XOR" | "SUB" if n.word(0) == n.word(1) => match n.word(0) {
                "AH" | "AX" => s.ah = Val::Const(0),
                "CX" => s.cx = Val::Const(0),
                _ => {}
            },
            "DIV" | "IDIV" => match n.ops.first().and_then(|o| self.size(o)) {
                Some(1) => s.div8 = Div::Result,
                Some(2) => s.div16 = Div::Result,
                _ => {}
            },
            "LOOP" => s.cx = Val::Const(0),
            _ => {}
        }
        if n.word(0) == "DX" && (m == "LEA" || (m == "MOV" && n.op(1).first().is_some_and(|t| t.upper == "OFFSET"))) {
            s.dx_addr = true;
            let mut names = n.op(1).iter().filter(|t| !matches!(t.upper.as_str(), "OFFSET" | "[" | "]"));
            if let (Some(t), None) = (names.next(), names.next()) {
                s.dx_sym = self.asm.symbols.iter().position(|y| y.name == t.upper && y.kind == "var");
            }
        }
        s
    }

    /// First instruction at or after node `i`, for the procedure that was entered at `fn_entry`.
    fn run_on(&self, mut i: usize, fn_entry: usize, own_proc: Option<&str>, from_start: bool) -> Next {
        loop {
            let Some(n) = self.nodes.get(i) else {
                return Next::Falls(Some(("no-exit", NO_EXIT, String::new())));
            };
            match &n.kind {
                Kind::Ins | Kind::Exit => return Next::Ins(i),
                Kind::JumpToCode => match self.labels.get("CODE") {
                    Some(&c) if c > i => i = c,
                    _ => return Next::Falls(None),
                },
                Kind::Data { certain: false } => return Next::Falls(None),
                Kind::Data { .. } if from_start => {
                    return Next::Falls(Some((
                        "data-first",
                        "The program starts with data, which would run as code: put the data after the code, or JMP over it",
                        String::new(),
                    )))
                }
                Kind::Data { .. } | Kind::Border => return Next::Falls(Some(("no-exit", NO_EXIT, String::new()))),
                Kind::Endp(name) => {
                    if fn_entry != self.entry && own_proc.is_some_and(|o| o == name || name.is_empty()) {
                        return Next::Falls(Some(("missing-ret", MISSING_RET, own_proc.unwrap_or("").into())));
                    }
                    i += 1;
                }
                Kind::Proc(name) => {
                    if i != fn_entry && self.called.binary_search(&i).is_ok() {
                        return Next::Falls(Some((
                            "falls-into-proc",
                            "Execution runs on into procedure {} below: end the code before it with RET, INT 20h or JMP",
                            name.clone(),
                        )));
                    }
                    i += 1;
                }
            }
        }
    }

    fn proc_around(&self, entry: usize) -> Option<&str> {
        self.nodes[..=entry].iter().enumerate().rev().find_map(|(i, n)| match &n.kind {
            Kind::Proc(name) => Some(Some(name.as_str())),
            Kind::Endp(_) if i != entry => Some(None),
            _ => None,
        })?
    }

    /// Follows all paths from `entry`. Fills `states` (and `touched`) and returns the procedure's
    /// effect, or `None` when the work limit is used up.
    fn flow(
        &self,
        entry: usize,
        effects: &HashMap<usize, Effect>,
        states: &mut [Option<St>],
        touched: &mut Vec<usize>,
        budget: &mut usize,
        report: &mut Analysis,
    ) -> Option<Effect> {
        let main = entry == self.entry;
        let own = self.proc_around(entry).map(str::to_string);
        let own = own.as_deref();
        let mut falls: Vec<(usize, &'static str, &'static str, String)> = Vec::new();
        let mut unsure_fall = false;
        let mut work: Vec<usize> = Vec::new();
        match self.run_on(entry, entry, own, main) {
            Next::Ins(i) => {
                states[i] = Some(St::entry(main));
                touched.push(i);
                work.push(i);
            }
            Next::Falls(why) => {
                if let Some((code, key, arg)) = why.filter(|w| w.0 == "data-first") {
                    falls.push((entry, code, key, arg));
                }
                unsure_fall = true;
            }
        }
        let mut effect: Option<Effect> = None;
        let mut rets: Vec<usize> = Vec::new();
        while let Some(i) = work.pop() {
            *budget = budget.checked_sub(1)?;
            let s = states[i].clone().unwrap();
            let n = &self.nodes[i];
            if n.kind == Kind::Exit {
                continue;
            }
            let m = n.mnem.as_str();
            let mut succ: Vec<(usize, St)> = Vec::new();
            let mut runs_on = true;
            let mut after = i + 1;
            match m {
                "RET" | "RETN" | "RETF" | "IRET" => {
                    runs_on = false;
                    rets.push(i);
                }
                "HLT" => runs_on = false,
                "JMP" => {
                    runs_on = false;
                    match n.target().and_then(|t| self.labels.get(t)) {
                        Some(&t) => match self.run_on(t, entry, None, false) {
                            Next::Ins(j) => succ.push((j, s.clone())),
                            Next::Falls(_) => unsure_fall = true,
                        },
                        None => unsure_fall = true,
                    }
                }
                _ if JUMPS.contains(&m) => {
                    if let Some(&t) = n.target().and_then(|t| self.labels.get(t)) {
                        if let Next::Ins(j) = self.run_on(t, entry, None, false) {
                            let mut st = s.clone();
                            if m == "JCXZ" {
                                st.cx = Val::Const(0);
                            } else if m.starts_with("LOOP") {
                                st.cx = Val::Any;
                            }
                            succ.push((j, st));
                        }
                    }
                }
                "INT" => match (self.constant(n.op(0)), s.ah) {
                    (Some(0x20 | 0x27 | 0x19), _) | (Some(0x21), Val::Const(0x00 | 0x31 | 0x4c)) => runs_on = false,
                    _ => {}
                },
                "CALL" => {
                    if let Some(e) = n.target().and_then(|t| self.labels.get(t)).and_then(|t| effects.get(t)) {
                        runs_on = e.returns;
                        while e.odd && matches!(self.nodes.get(after), Some(Node { kind: Kind::Data { .. }, .. })) {
                            after += 1;
                        }
                    }
                }
                _ => {}
            }
            if runs_on {
                let st = self.step(i, &s, effects);
                match self.run_on(after, entry, own, false) {
                    Next::Ins(j) => succ.push((j, st)),
                    Next::Falls(Some((code, key, arg))) if !st.maybe_ended => falls.push((i, code, key, arg)),
                    Next::Falls(_) => unsure_fall = true,
                }
            }
            for (j, st) in succ {
                let new = match &states[j] {
                    None => {
                        touched.push(j);
                        st
                    }
                    Some(old) => {
                        let mut joined = old.join(&st);
                        // The first pass through a loop decides whether a register was ever set.
                        if j <= i {
                            joined.ah = if old.ah == Val::Unset { Val::Unset } else { joined.ah };
                            joined.cx = if old.cx == Val::Unset { Val::Unset } else { joined.cx };
                        }
                        if joined == *old {
                            continue;
                        }
                        joined
                    }
                };
                states[j] = Some(new);
                work.push(j);
            }
        }

        rets.sort_unstable();
        rets.dedup();
        falls.sort_by_key(|f| f.0);
        falls.dedup();
        for &r in &rets {
            let s = states[r].as_ref().unwrap();
            let n = &self.nodes[r];
            let args = if n.ops.is_empty() { Some(0) } else { self.constant(n.op(0)).map(|v| v as i32 / 2) };
            let near = n.mnem != "RETF" && n.mnem != "IRET" && !n.far;
            let depth = match (s.depth, args) {
                (Some(d), Some(a)) if near && (d == 0 || s.popped_ret) => Some(d - a),
                _ => None,
            };
            let e = Effect { returns: true, depth, odd: s.popped_ret };
            effect = Some(match effect {
                None => e,
                Some(o) => Effect {
                    returns: true,
                    depth: if o.depth == e.depth { e.depth } else { None },
                    odd: o.odd || e.odd,
                },
            });
        }
        let effect = match effect {
            Some(e) if falls.is_empty() && !unsure_fall => e,
            Some(e) => Effect { depth: None, ..e },
            None => Effect { returns: !falls.is_empty() || unsure_fall, depth: None, odd: false },
        };

        for (i, code, key, arg) in falls {
            self.say(&mut report.lints, i, code, key, if arg.is_empty() { vec![] } else { vec![arg] });
        }
        touched.sort_unstable();
        for &i in touched.iter() {
            let (n, s) = (&self.nodes[i], states[i].as_ref().unwrap());
            if let (true, "INT", Some(int), Val::Const(ah)) = (n.user, n.mnem.as_str(), self.constant(n.op(0)), s.ah) {
                report.services.push(Service { line: n.line, int: int as u8, ah: ah as u8 });
            }
            self.check_ins(i, s, main, &mut report.lints);
        }
        Some(effect)
    }

    fn say(&self, out: &mut Vec<Lint>, i: usize, code: &'static str, key: &'static str, args: Vec<String>) {
        let n = &self.nodes[i];
        // Lines of the user's own macros are reported where the macro is used; emu8086.inc is trusted.
        if n.line > 0 && !n.inc {
            out.push(Lint { line: n.line, code, key, args });
        }
    }

    fn check_ins(&self, i: usize, s: &St, main: bool, out: &mut Vec<Lint>) {
        let n = &self.nodes[i];
        let m = n.mnem.as_str();
        if m == "INT" && self.constant(n.op(0)) == Some(0x21) {
            if s.ah == Val::Unset {
                self.say(out, i, "int21-no-ah", "INT 21h but AH was never set: the function number goes in AH", vec![]);
            }
            if s.ah == Val::Const(9) {
                if let Some(sym) = s.dx_sym.map(|k| &self.asm.symbols[k]).filter(|y| self.lacks_dollar(y)) {
                    self.say(
                        out,
                        i,
                        "no-dollar",
                        "{} has no '$' at the end, so INT 21h / AH=9 prints past it",
                        vec![sym.name.clone()],
                    );
                }
            }
        }
        if n.is_ret() {
            self.check_ret(i, s, main, out);
        }
        if matches!(m, "DIV" | "IDIV") {
            match n.ops.first().and_then(|o| self.size(o)) {
                Some(2) if s.div16 == Div::RemainderUsed => self.say(
                    out,
                    i,
                    "div-stale-dx",
                    "16-bit {} divides DX:AX, and DX still holds the last remainder: clear it with XOR DX, DX",
                    vec![m.into()],
                ),
                Some(2) if s.dx_addr => self.say(
                    out,
                    i,
                    "div-stale-dx",
                    "16-bit {} divides DX:AX, and DX still holds an address: clear it with XOR DX, DX",
                    vec![m.into()],
                ),
                Some(1) if s.div8 == Div::RemainderUsed => self.say(
                    out,
                    i,
                    "div-stale-ah",
                    "8-bit {} divides AX, and AH still holds the last remainder: clear it with MOV AH, 0",
                    vec![m.into()],
                ),
                _ => {}
            }
        }
        if m == "LOOP" {
            match s.cx {
                Val::Const(0) => self.say(
                    out,
                    i,
                    "loop-cx",
                    "CX is 0 here, so LOOP runs 65536 times: save CX with PUSH/POP around the inner loop",
                    vec![],
                ),
                Val::Unset => self.say(out, i, "loop-cx", "LOOP counts with CX, but CX was never set", vec![]),
                _ => {}
            }
        }
    }

    fn check_ret(&self, i: usize, s: &St, main: bool, out: &mut Vec<Lint>) {
        // The main part of an EXE ends with other idioms (PUSH DS / PUSH 0 / RETF).
        if main && self.asm.format != OutputFormat::Com {
            return;
        }
        // PUSH right before RET is a jump through the stack.
        let jump = i > 0 && self.nodes[i - 1].mnem == "PUSH";
        let Some(d) = s.depth.filter(|_| !jump) else { return };
        if d > 0 && !s.popped_ret {
            self.say(
                out,
                i,
                "stack-imbalance",
                "RET with {} pushed value(s) still on the stack: it returns to a wrong address. Add the missing POP",
                vec![d.to_string()],
            );
        } else if d < 0 && s.last_pop == Some(true) {
            self.say(
                out,
                i,
                "stack-imbalance",
                "{} POP too many before RET: the return address is gone",
                vec![(-d).to_string()],
            );
        }
    }

    fn lacks_dollar(&self, sym: &SymbolEntry) -> bool {
        if !matches!(sym.format_hint, VarFormatHint::String | VarFormatHint::Ascii) || sym.size != 1 {
            return false;
        }
        let start = match self.asm.format {
            OutputFormat::Exe => (sym.phys_addr as usize).checked_sub((self.asm.load_segment as usize) << 4),
            _ => (sym.offset as usize).checked_sub(self.asm.load_offset as usize),
        };
        let Some(rest) = start.and_then(|p| self.asm.code_image.get(p..)) else {
            return false;
        };
        // A program that stores '$' itself ends the text at run time.
        !rest.contains(&b'$') && !self.nodes.iter().any(|n| n.ops.iter().any(|o| self.constant(o) == Some(0x24)))
    }

    fn check(&self, out: &mut Analysis) {
        if self.nodes.is_empty() || self.entry >= self.nodes.len() {
            return;
        }
        let mut entries = vec![self.entry];
        entries.extend(self.called.iter().copied().filter(|&e| e != self.entry && e < self.nodes.len()));
        let mut states: Vec<Option<St>> = vec![None; self.nodes.len()];
        let mut touched = Vec::new();
        let mut effects: HashMap<usize, Effect> =
            entries.iter().map(|&e| (e, Effect { returns: true, depth: Some(0), odd: false })).collect();
        // Procedures may share code; the limit keeps strange files from taking quadratic time.
        let mut budget = 60 * self.nodes.len() + 1000;
        let mut found = Analysis::default();
        for round in 0..4 {
            let last = round == 3;
            let mut changed = false;
            found = Analysis::default();
            for &e in &entries {
                let eff = self.flow(e, &effects, &mut states, &mut touched, &mut budget, &mut found);
                for i in touched.drain(..) {
                    states[i] = None;
                }
                let Some(eff) = eff else { return };
                changed |= effects.insert(e, eff) != Some(eff);
            }
            if !changed || last {
                break;
            }
        }
        out.lints.append(&mut found.lints);
        out.services = found.services;
        let out = &mut out.lints;
        self.check_segments(out);
        self.check_unreachable(out);
        self.check_org(out);
        self.check_sizes(out);
    }

    /// `MOV [SI], 5` writes one byte, but nothing on the line says so. Characters are bytes, and a
    /// number over 255 needs a word, so those are clear.
    fn check_sizes(&self, out: &mut Vec<Lint>) {
        for (i, n) in self.nodes.iter().enumerate().filter(|(_, n)| n.kind == Kind::Ins) {
            let op = n.op(0);
            if !op.iter().any(|t| t.upper == "[") || self.size(op).is_some() {
                continue;
            }
            let unclear = match n.mnem.as_str() {
                "INC" | "DEC" | "NEG" | "NOT" | "MUL" | "IMUL" | "DIV" | "IDIV" => n.ops.len() == 1,
                "SHL" | "SAL" | "SHR" | "SAR" | "ROL" | "ROR" | "RCL" | "RCR" => n.ops.len() == 2,
                "MOV" | "ADD" | "ADC" | "SUB" | "SBB" | "CMP" | "AND" | "OR" | "XOR" | "TEST" => {
                    n.op(1).first().is_some_and(|t| t.kind != TokenKind::String)
                        && self.constant(n.op(1)).is_some_and(|v| v <= 0xFF)
                }
                _ => false,
            };
            if unclear {
                let text: String = op.iter().map(|t| t.text.as_str()).collect();
                self.say(
                    out,
                    i,
                    "unclear-size",
                    "{} has no size, so one byte is used: write BYTE PTR or WORD PTR before it",
                    vec![text],
                );
            }
        }
    }

    fn check_segments(&self, out: &mut Vec<Lint>) {
        if self.asm.format != OutputFormat::Exe {
            return;
        }
        let code_seg = self.asm.initial_registers.cs;
        if !self.sets_ds {
            let hit = self.nodes.iter().enumerate().find_map(|(i, n)| {
                if !n.user || n.seg_prefix || n.kind != Kind::Ins || n.mnem == "LEA" || JUMPS.contains(&n.mnem.as_str())
                {
                    return None;
                }
                let name = n
                    .ops
                    .iter()
                    .filter(|o| !o.iter().any(|t| t.upper == "OFFSET" || t.upper == "SEG" || is_seg(&t.upper)))
                    .flatten()
                    .find_map(|t| {
                        (t.kind == TokenKind::Ident)
                            .then(|| self.symbol(&t.upper))
                            .flatten()
                            .filter(|s| s.kind == "var" && s.segment != code_seg)
                    })?;
                Some((i, name.name.clone()))
            });
            if let Some((i, name)) = hit {
                self.say(
                    out,
                    i,
                    "ds-not-set",
                    "{} is in the data segment, but DS is never set: MOV AX, data / MOV DS, AX",
                    vec![name],
                );
            }
        }
        if !self.sets_es {
            let string_op =
                |m: &str| matches!(m, "MOVSB" | "MOVSW" | "STOSB" | "STOSW" | "SCASB" | "SCASW" | "CMPSB" | "CMPSW");
            if let Some((i, n)) = self.nodes.iter().enumerate().find(|(_, n)| n.user && string_op(&n.mnem)) {
                self.say(
                    out,
                    i,
                    "es-not-set",
                    "{} uses ES:DI, but ES is never set: MOV AX, data / MOV ES, AX",
                    vec![n.mnem.clone()],
                );
            }
        }
    }

    fn check_unreachable(&self, out: &mut Vec<Lint>) {
        // `JMP $+5` can land on a line without a label.
        if self.nodes.iter().any(|n| {
            n.ops.first().is_some_and(|o| o.iter().any(|t| t.kind == TokenKind::Dollar))
                && (n.mnem == "JMP" || JUMPS.contains(&n.mnem.as_str()))
        }) {
            return;
        }
        let mut labelled = vec![false; self.nodes.len() + 1];
        for &i in self.labels.values() {
            labelled[i] = true;
        }
        for i in 1..self.nodes.len() {
            let (a, b) = (&self.nodes[i - 1], &self.nodes[i]);
            let leaves = a.mnem == "JMP" || a.is_ret() || a.mnem == "IRET";
            if !leaves || !a.user || !b.user || b.kind != Kind::Ins || labelled[i] {
                continue;
            }
            // A spare ending after a jump is harmless and common in templates.
            let spare = b.is_ret()
                || matches!(b.mnem.as_str(), "HLT" | "NOP" | "INT" | "JMP")
                || (b.mnem == "MOV" && matches!(b.word(0), "AH" | "AX"));
            if !spare {
                self.say(
                    out,
                    i,
                    "unreachable",
                    "This line never runs: the {} above always leaves, and no label is here",
                    vec![a.mnem.clone()],
                );
            }
        }
    }

    fn check_org(&self, out: &mut Vec<Lint>) {
        if self.asm.format != OutputFormat::Bin
            || self.has_org
            || self.asm.binf.as_ref().is_none_or(|b| b.load_segment != 0x0500)
        {
            return;
        }
        let dos = |n: &Node| n.user && n.mnem == "INT" && matches!(self.constant(n.op(0)), Some(0x20 | 0x21));
        if let Some((i, _)) = self.nodes.iter().enumerate().find(|(_, n)| dos(n)) {
            self.say(out, i, "no-org", "DOS program without ORG 100h: it is assembled as .bin, not as .com", vec![]);
        }
    }
}

fn is_seg(w: &str) -> bool {
    matches!(w, "CS" | "DS" | "ES" | "SS")
}

fn is_data(w: &str) -> bool {
    matches!(w, "DB" | "DW" | "DD" | "DQ" | "DT")
}

fn reg_mask(w: &str) -> u8 {
    match w {
        "AX" => AH | AL,
        "AH" => AH,
        "AL" => AL,
        "CX" | "CH" | "CL" => CX,
        "DX" | "DH" | "DL" => DX,
        _ => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn codes(src: &str) -> Vec<(usize, &'static str)> {
        let asm = crate::assembler::assemble(src);
        lint(src, &asm).into_iter().map(|l| (l.line, l.code)).collect()
    }

    /// For each rule: a wrong program with the line to report, and its corrected version.
    const RULES: &[(&str, usize, &str, &str)] = &[
        (
            "unclear-size",
            3,
            "org 100h\nmov si, 200h\nmov [si], 5\nret",
            "org 100h\nmov si, 200h\nmov byte ptr [si], 5\nret",
        ),
        ("unclear-size", 2, "org 100h\ninc [bx+si]\nret", "org 100h\ninc word ptr [bx+si]\nret"),
        ("unclear-size", 2, "org 100h\nshl es:[di], 1\nret", "org 100h\nshl w.es:[di], 1\nret"),
        (
            "int21-no-ah",
            3,
            "org 100h\nmov dl, 'A'\nint 21h\nret",
            "org 100h\nmov dl, 'A'\nmov ah, 2\nint 21h\nret",
        ),
        (
            "stack-imbalance",
            7,
            "org 100h\ncall f\nret\nf proc\npush ax\ninc bx\nret\nf endp",
            "org 100h\ncall f\nret\nf proc\npush ax\npop ax\nret\nf endp",
        ),
        (
            "stack-imbalance",
            7,
            "org 100h\ncall f\nret\nf proc\npop bx\nmov ax, 1\nret\nf endp",
            "org 100h\ncall f\nret\nf proc\npush bx\npop bx\nmov ax, 1\nret\nf endp",
        ),
        (
            "missing-ret",
            5,
            "org 100h\ncall f\nret\nf proc\nmov ax, 1\nf endp\ng proc\nret\ng endp",
            "org 100h\ncall f\nret\nf proc\nmov ax, 1\nret\nf endp\ng proc\nret\ng endp",
        ),
        (
            "no-exit",
            3,
            "org 100h\nmov ah, 2\nint 21h\nmsg db 'hello$'",
            "org 100h\nmov ah, 2\nint 21h\nret\nmsg db 'hello$'",
        ),
        (
            "data-first",
            2,
            "org 100h\nmsg db 'hello$'\nmov ah, 9\nlea dx, msg\nint 21h\nret",
            "org 100h\njmp start\nmsg db 'hello$'\nstart: mov ah, 9\nlea dx, msg\nint 21h\nret",
        ),
        (
            "falls-into-proc",
            3,
            "org 100h\ncall f\nmov ax, 1\nf proc\nret\nf endp",
            "org 100h\ncall f\nmov ax, 1\nret\nf proc\nret\nf endp",
        ),
        (
            "no-dollar",
            4,
            "org 100h\nmov ah, 9\nlea dx, msg\nint 21h\nret\nmsg db 'hello'",
            "org 100h\nmov ah, 9\nlea dx, msg\nint 21h\nret\nmsg db 'hello', 13, 10, '$'",
        ),
        (
            "div-stale-dx",
            3,
            "org 100h\nmov bx, 10\na: div bx\npush dx\ninc cx\ncmp ax, 0\njne a\nb: pop dx\nloop b\nret",
            "org 100h\nmov bx, 10\na: xor dx, dx\ndiv bx\npush dx\ninc cx\ncmp ax, 0\njne a\nb: pop dx\nloop b\nret",
        ),
        (
            "div-stale-dx",
            3,
            "org 100h\nlea dx, msg\ndiv bx\nret\nmsg db 'a$'",
            "org 100h\nlea dx, msg\nmov dx, 0\ndiv bx\nret\nmsg db 'a$'",
        ),
        (
            "div-stale-ah",
            5,
            "org 100h\nmov ax, 123\nmov bl, 10\na:\ndiv bl\nmov [si], ah\ninc si\ncmp al, 0\njne a\nret",
            "org 100h\nmov ax, 123\nmov bl, 10\na:\nmov ah, 0\ndiv bl\nmov [si], ah\ninc si\ncmp al, 0\njne a\nret",
        ),
        (
            "missing-include",
            2,
            "org 100h\nprint 'hello'\nret",
            "include 'emu8086.inc'\norg 100h\nprint 'hello'\nret",
        ),
        (
            "missing-define",
            4,
            "include 'emu8086.inc'\norg 100h\nmov ax, 5\ncall print_num\nret",
            "include 'emu8086.inc'\norg 100h\nmov ax, 5\ncall print_num\nret\ndefine_print_num\ndefine_print_num_uns\nend",
        ),
        (
            "ds-not-set",
            6,
            "data segment\nx dw 5\nends\ncode segment\nstart:\nmov ax, x\nmov ah, 4ch\nint 21h\nends\nend start",
            "data segment\nx dw 5\nends\ncode segment\nstart:\nmov ax, data\nmov ds, ax\nmov ax, x\nmov ah, 4ch\nint 21h\nends\nend start",
        ),
        (
            "es-not-set",
            8,
            "data segment\nx db 5 dup(0)\nends\ncode segment\nstart:\nmov ax, data\nmov ds, ax\nrep stosb\nmov ah, 4ch\nint 21h\nends\nend start",
            "data segment\nx db 5 dup(0)\nends\ncode segment\nstart:\nmov ax, data\nmov ds, ax\nmov es, ax\nrep stosb\nmov ah, 4ch\nint 21h\nends\nend start",
        ),
        (
            "loop-cx",
            6,
            "org 100h\nmov cx, 3\na: mov cx, 4\nb: inc ax\nloop b\nloop a\nret",
            "org 100h\nmov cx, 3\na: push cx\nmov cx, 4\nb: inc ax\nloop b\npop cx\nloop a\nret",
        ),
        ("loop-cx", 3, "org 100h\na: inc ax\nloop a\nret", "org 100h\nmov cx, 5\na: inc ax\nloop a\nret"),
        (
            "unreachable",
            4,
            "org 100h\na: inc ax\njmp a\nadd bx, 2\nret",
            "org 100h\na: inc ax\ncmp ax, 9\njb a\nadd bx, 2\nret",
        ),
        ("no-org", 3, "mov ah, 2\nmov dl, 'A'\nint 21h\nhlt", "org 100h\nmov ah, 2\nmov dl, 'A'\nint 21h\nhlt"),
    ];

    #[test]
    fn every_rule_has_a_wrong_and_a_clean_example() {
        for (code, line, bad, clean) in RULES {
            assert_eq!(codes(bad), [(*line, *code)], "wrong example:\n{bad}");
            assert_eq!(codes(clean), [], "clean example of {code}:\n{clean}");
        }
        // Every rule name in this file is covered by the table.
        let source = include_str!("lint.rs").split("#[cfg(test)]").next().unwrap();
        for rule in [
            "int21-no-ah",
            "stack-imbalance",
            "missing-ret",
            "no-exit",
            "data-first",
            "falls-into-proc",
            "no-dollar",
            "div-stale-dx",
            "div-stale-ah",
            "missing-include",
            "missing-define",
            "ds-not-set",
            "es-not-set",
            "loop-cx",
            "unreachable",
            "no-org",
            "unclear-size",
        ] {
            assert!(source.contains(&format!("\"{rule}\"")) && RULES.iter().any(|r| r.0 == rule), "{rule}");
        }
    }

    /// Correct programs that look suspicious at first sight.
    #[test]
    fn idioms_stay_silent() {
        let clean = [
            // AH set in other ways.
            "org 100h\nmov ax, 0900h\nlea dx, m\nint 21h\nret\nm db 'a$'",
            "org 100h\ncall f\nint 21h\nret\nf: mov ah, 2\nret",
            "putc2 macro c\nmov ah, 2\nmov dl, c\nint 21h\nendm\norg 100h\nputc2 'x'\nint 21h\nret",
            "org 100h\nmov ah, 2\ncmp al, 1\nje a\nmov ah, 6\na: int 21h\nret",
            // Programs that end without RET.
            "org 100h\nmov ax, 1\nint 20h",
            "org 100h\nmov ax, 1\nhlt",
            "org 100h\nmov ax, 4c00h\nint 21h",
            "org 100h\na: jmp a",
            "org 100h\nmov ah, 9\nlea dx, m\nint 21h\nmov ah, 0\nint 16h\nret\nm db 'hi$'",
            // PUSH and POP on different branches.
            "org 100h\ncall f\nret\nf proc\npush ax\ncmp ax, 1\nje a\npop ax\nret\na: pop ax\nret\nf endp",
            // Digits are pushed in a loop and popped in another.
            "org 100h\ncall f\nret\nf proc\nmov cx, 0\nmov bx, 10\na: xor dx, dx\ndiv bx\npush dx\ninc cx\ntest ax, ax\njnz a\nb: pop dx\nloop b\nret\nf endp",
            // Return address saved, parameters on the stack, ret n.
            "org 100h\npush 5\ncall f\nret\nf proc\npop bx\npop ax\npush bx\nret\nf endp",
            "org 100h\npush 5\ncall f\nret\nf proc\npush bp\nmov bp, sp\nmov ax, [bp+4]\npop bp\nret 2\nf endp",
            // Jump through the stack.
            "org 100h\npush offset a\nret\na: int 20h",
            // A procedure may end in another one's code on purpose.
            "org 100h\ncall f\nret\nf proc\nmov ax, 1\njmp g\nf endp\ng proc\nret\ng endp",
            // 10000 / 10 / 10: the remainder is always zero.
            "org 100h\nmov ax, 10000\nmov bx, 10\nmov dx, 0\na: div bx\ncmp ax, 1\nja a\nret",
            // '$' stored by the program, or written as 24h.
            "org 100h\nmov m[2], '$'\nmov ah, 9\nlea dx, m\nint 21h\nret\nm db 'ab', 0",
            // .data before .code in a COM program is skipped by the assembler.
            "org 100h\n.data\nm db 'a$'\n.code\nmov ah, 9\nlea dx, m\nint 21h\nret",
            // Exit through a procedure.
            "org 100h\nmov ax, 1\ncall quit\nm db 'text'\nquit proc\nmov ah, 4ch\nint 21h\nquit endp",
            // Skipped instruction without a label.
            "org 100h\njmp $+3\nnop\nadd ax, 1\nret",
            "include 'emu8086.inc'\norg 100h\ncall pthis\ndb 'text', 0\ncall scan_num\nret\ndefine_pthis\ndefine_scan_num\nend",
            // Own names that emu8086.inc also uses.
            "org 100h\nmov cx, 3\nprint: mov ah, 2\nmov dl, 'a'\nint 21h\nloop print\nret",
            "org 100h\ncall print_num\nret\nprint_num:\nmov ah, 2\nint 21h\nret",
            // Hand-written machine code.
            "org 100h\nmov ax, 1\ndb 0cdh, 20h",
            // The size is clear: a character, a register, a variable, a number that needs a word.
            "org 100h\nmov [si], 'a'\nmov [si], al\nmov [si], 300\nadd m[si], 5\ninc m\nret\nm db 1, 2",
            // Boot sector.
            "#make_boot#\norg 7c00h\nmov ah, 0eh\nmov al, 'A'\nint 10h\nint 19h",
        ];
        for src in clean {
            let asm = crate::assembler::assemble(src);
            assert!(asm.ok, "{src}\n{:?}", asm.errors);
            assert_eq!(codes(src), [], "{src}");
        }
    }

    #[test]
    fn finds_the_function_behind_an_int() {
        let src =
            "org 100h\nmov ah, 9\ncall f\nmov ah, 2\na: int 21h\nloop a\nint 16h\nret\nf: mov ax, 0e41h\nint 10h\nret";
        let got = analyze(src, &crate::assembler::assemble(src)).services;
        let of = |line| got.iter().find(|s| s.line == line).map(|s| (s.int, s.ah));
        assert_eq!((of(5), of(7), of(10)), (Some((0x21, 2)), Some((0x16, 2)), Some((0x10, 0x0e))));
    }

    /// The warning about sizes says "one byte"; this is what the assembler does.
    #[test]
    fn memory_without_a_size_is_a_byte() {
        for (bare, sized) in
            [("mov [si], 5", "mov byte ptr [si], 5"), ("inc [bx]", "inc byte ptr [bx]"), ("shl [di], 1", "shl byte ptr [di], 1"), ("cmp [si], 5", "cmp byte ptr [si], 5"), ("mul [si]", "mul byte ptr [si]")]
        {
            let bytes = |l: &str| crate::assembler::assemble(&format!("org 100h\n{l}\nret")).binary;
            assert_eq!(bytes(bare), bytes(sized), "{bare}");
        }
    }

    #[test]
    fn broken_programs_get_no_flow_warnings() {
        assert_eq!(codes("org 100h\nmov ax,\nint 21h"), []);
        assert_eq!(codes(""), []);
        assert_eq!(codes("org 100h"), []);
    }

    #[test]
    fn messages_have_a_turkish_translation() {
        for (_, _, bad, _) in RULES {
            for l in lint(bad, &crate::assembler::assemble(bad)) {
                assert!(crate::i18n::tr_asm::TABLE.iter().any(|(en, _)| *en == l.key), "{}", l.key);
            }
        }
    }
}

//! Expressions over the CPU state for breakpoints, stop conditions, watches, the editor's live
//! values and the DAP server: `AX`, `[DS:SI]`, `word ptr [BX+2]`, `count == 5 && ZF`, `arr[SI]`.
//!
//! - Numbers follow the assembler: `1234h`, `0x1F`, `1010b`, `17o`, `'A'`, decimal.
//! - `[x]` is the byte at `DS:x` (`SS:x` when BP is used) and offsets wrap at 64 KB. A plain
//!   number above FFFFh is a physical address. Inside brackets a variable name is its offset.
//! - Arithmetic does not wrap (`AX + 1` can be 10000h). Registers and memory are unsigned, unless
//!   they are compared with a negative number (`AL == -1`) or marked `signed`.

use super::Cpu8086;
use crate::types::{flag_masks, phys_addr, AssemblerResult, SymbolEntry, VarFormatHint};

/// Deeper nesting is refused, so a hostile expression cannot exhaust the stack.
const MAX_DEPTH: usize = 48;
/// Elements shown for an array.
const MAX_ELEMENTS: usize = 16;

/// Where a value came from; `assign` writes there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// Upper-case name.
    Reg(&'static str),
    Mem { seg: u16, off: u16 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Value {
    pub v: i64,
    /// 1 for a flag, 8/16/32/64 for registers and memory, 0 for numbers and results.
    pub bits: u8,
    pub place: Option<Place>,
}

impl Value {
    fn num(v: i64) -> Self {
        Value { v, bits: 0, place: None }
    }

    fn as_signed(self) -> i64 {
        match self.bits {
            8 => self.v as u8 as i8 as i64,
            16 => self.v as u16 as i16 as i64,
            32 => self.v as u32 as i32 as i64,
            _ => self.v,
        }
    }
}

impl std::fmt::Display for Value {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let v = self.v;
        let signed = self.as_signed();
        let sign = if signed < 0 { format!(", {signed}") } else { String::new() };
        match self.bits {
            1 => write!(f, "{v}"),
            8 => {
                write!(f, "{v:02X}h ({v}{sign})")?;
                match v {
                    0x20..=0x7E => write!(f, " '{}'", v as u8 as char),
                    _ => Ok(()),
                }
            }
            16 => write!(f, "{v:04X}h ({v}{sign})"),
            32 => write!(f, "{v:08X}h ({v}{sign})"),
            64 => write!(f, "{v:016X}h ({v})"),
            _ if v < 0 => write!(f, "{v}"),
            _ => write!(f, "{v} ({v:X}h)"),
        }
    }
}

const REGS: [&str; 22] = [
    "AX", "BX", "CX", "DX", "SP", "BP", "SI", "DI", "CS", "DS", "ES", "SS", "IP", "FLAGS", "AL", "AH", "BL", "BH",
    "CL", "CH", "DL", "DH",
];
const FLAGS: [(&str, u16); 9] = [
    ("CF", flag_masks::CF),
    ("PF", flag_masks::PF),
    ("AF", flag_masks::AF),
    ("ZF", flag_masks::ZF),
    ("SF", flag_masks::SF),
    ("TF", flag_masks::TF),
    ("IF", flag_masks::IF),
    ("DF", flag_masks::DF),
    ("OF", flag_masks::OF),
];

impl Cpu8086 {
    /// A register or flag by name (any case).
    pub fn reg_value(&self, name: &str) -> Option<Value> {
        let r = &self.regs;
        if let Some(&(name, mask)) = FLAGS.iter().find(|(n, _)| n.eq_ignore_ascii_case(name)) {
            return Some(Value { v: i64::from(r.flags & mask != 0), bits: 1, place: Some(Place::Reg(name)) });
        }
        let name = *REGS.iter().find(|n| n.eq_ignore_ascii_case(name))?;
        let (v, bits) = match name {
            "AX" => (r.ax, 16),
            "BX" => (r.bx, 16),
            "CX" => (r.cx, 16),
            "DX" => (r.dx, 16),
            "SP" => (r.sp, 16),
            "BP" => (r.bp, 16),
            "SI" => (r.si, 16),
            "DI" => (r.di, 16),
            "CS" => (r.cs, 16),
            "DS" => (r.ds, 16),
            "ES" => (r.es, 16),
            "SS" => (r.ss, 16),
            "IP" => (r.ip, 16),
            "FLAGS" => (r.flags, 16),
            "AL" => (r.ax & 0xFF, 8),
            "AH" => (r.ax >> 8, 8),
            "BL" => (r.bx & 0xFF, 8),
            "BH" => (r.bx >> 8, 8),
            "CL" => (r.cx & 0xFF, 8),
            "CH" => (r.cx >> 8, 8),
            "DL" => (r.dx & 0xFF, 8),
            _ => (r.dx >> 8, 8),
        };
        Some(Value { v: v as i64, bits, place: Some(Place::Reg(name)) })
    }

    fn set_reg_value(&mut self, name: &str, v: u16) {
        let r = &mut self.regs;
        if let Some(&(_, mask)) = FLAGS.iter().find(|(n, _)| *n == name) {
            r.flags = if v != 0 { r.flags | mask } else { r.flags & !mask };
            return;
        }
        let lo = |old: u16| (old & 0xFF00) | v;
        let hi = |old: u16| (old & 0x00FF) | (v << 8);
        match name {
            "AX" => r.ax = v,
            "BX" => r.bx = v,
            "CX" => r.cx = v,
            "DX" => r.dx = v,
            "SP" => r.sp = v,
            "BP" => r.bp = v,
            "SI" => r.si = v,
            "DI" => r.di = v,
            "CS" => r.cs = v,
            "DS" => r.ds = v,
            "ES" => r.es = v,
            "SS" => r.ss = v,
            "IP" => r.ip = v,
            "FLAGS" => r.flags = v,
            "AL" => r.ax = lo(r.ax),
            "AH" => r.ax = hi(r.ax),
            "BL" => r.bx = lo(r.bx),
            "BH" => r.bx = hi(r.bx),
            "CL" => r.cx = lo(r.cx),
            "CH" => r.cx = hi(r.cx),
            "DL" => r.dx = lo(r.dx),
            "DH" => r.dx = hi(r.dx),
            _ => {}
        }
    }

    pub fn loaded_program(&self) -> Option<&AssemblerResult> {
        self.last_loaded_program.as_ref()
    }

    /// Symbols of the loaded program.
    pub fn symbols(&self) -> &[SymbolEntry] {
        self.loaded_program().map_or(&[], |p| p.symbols.as_slice())
    }

    fn symbol(&self, name: &str) -> Option<&SymbolEntry> {
        self.symbols().iter().find(|s| s.kind != "segment" && s.name.eq_ignore_ascii_case(name))
    }

    fn mem_value(&self, seg: u16, off: u16, bytes: u8) -> Value {
        let bytes = bytes.clamp(1, 8);
        let v = (0..bytes as u16)
            .rev()
            .fold(0u64, |acc, i| (acc << 8) | self.read_mem8(seg, off.wrapping_add(i)) as u64);
        Value { v: v as i64, bits: bytes * 8, place: Some(Place::Mem { seg, off }) }
    }

    pub fn eval(&self, expr: &str) -> Result<Value, String> {
        Parser { cpu: self, src: expr, pos: 0, depth: 0, skip: 0 }.parse()
    }

    /// Errors that do not depend on the current register values: syntax and unknown names.
    pub fn check_expr(&self, expr: &str) -> Result<(), String> {
        Parser { cpu: self, src: expr, pos: 0, depth: 0, skip: 1 }.parse().map(|_| ())
    }

    pub fn evaluate_condition(&self, expr: &str) -> Result<bool, String> {
        self.eval(expr).map(|v| v.v != 0)
    }

    /// Text of an expression's value; a variable with several elements is listed.
    pub fn describe(&self, expr: &str) -> Result<String, String> {
        if let Some(s) = self.symbol(expr.trim()).filter(|s| s.kind == "var" && s.elements > 1) {
            let size = s.size.max(1);
            let at = |i: usize| self.mem_value(s.segment, s.offset.wrapping_add((i * size as usize) as u16), size).v;
            let more = if s.elements > MAX_ELEMENTS { ", ..." } else { "" };
            if size == 1 && matches!(s.format_hint, VarFormatHint::Ascii | VarFormatHint::String) {
                let n = s.elements.min(MAX_ELEMENTS * 4);
                let text: String = (0..n)
                    .map(|i| at(i) as u8)
                    .map(|b| if (0x20..0x7F).contains(&b) { b as char } else { '.' })
                    .collect();
                return Ok(format!("\"{text}\"{}", if s.elements > n { "..." } else { "" }));
            }
            let items: Vec<String> = (0..s.elements.min(MAX_ELEMENTS)).map(|i| (at(i) as u64).to_string()).collect();
            return Ok(format!("{{{}{more}}}", items.join(", ")));
        }
        self.eval(expr).map(|v| v.to_string())
    }

    /// Writes `value` (an expression) to the register, flag or memory that `target` names.
    pub fn assign(&mut self, target: &str, value: &str) -> Result<Value, String> {
        let to = self.eval(target)?;
        let place = to.place.ok_or_else(|| format!("'{}' cannot be changed", target.trim()))?;
        let v = self.eval(value)?.v;
        let fits = match to.bits {
            1 => (0..=1).contains(&v),
            64 => true,
            b => v >= -(1i64 << (b - 1)) && v < (1i64 << b),
        };
        if !fits {
            return Err(format!("{v} does not fit in {} bits", to.bits));
        }
        match place {
            Place::Reg(name) => {
                let mask = if to.bits == 8 { 0xFF } else { 0xFFFF };
                self.set_reg_value(name, v as u16 & mask);
            }
            Place::Mem { seg, off } => {
                for i in 0..(to.bits / 8) as u16 {
                    self.write_mem8(seg, off.wrapping_add(i), (v >> (8 * i)) as u8);
                }
            }
        }
        self.eval(target)
    }
}

struct Parser<'a> {
    cpu: &'a Cpu8086,
    src: &'a str,
    pos: usize,
    depth: usize,
    /// Above zero while only the syntax matters, e.g. the right side of `0 && ...`.
    skip: usize,
}

#[derive(Default)]
struct AddrCtx {
    uses_bp: bool,
    uses_name: bool,
    /// Element size of the variable in the address
    size: Option<u8>,
}

type Res = Result<Value, String>;

fn is_ident(b: u8) -> bool {
    b.is_ascii_alphanumeric() || matches!(b, b'_' | b'@' | b'?' | b'.')
}

fn bool_val(b: bool) -> Value {
    Value::num(b as i64)
}

/// Both sides as plain numbers: next to a negative number, a register counts as signed.
fn comparable(a: Value, b: Value) -> (i64, i64) {
    if a.bits > 1 && b.bits == 0 && b.v < 0 {
        (a.as_signed(), b.v)
    } else if b.bits > 1 && a.bits == 0 && a.v < 0 {
        (a.v, b.as_signed())
    } else {
        (a.v, b.v)
    }
}

impl<'a> Parser<'a> {
    fn parse(&mut self) -> Res {
        let v = self.or()?;
        self.ws();
        if self.pos < self.src.len() {
            return Err(format!("Unexpected token '{}'", self.rest()));
        }
        Ok(v)
    }

    fn rest(&self) -> &'a str {
        self.src.get(self.pos..).unwrap_or("")
    }

    fn peek(&self) -> Option<u8> {
        self.src.as_bytes().get(self.pos).copied()
    }

    fn ws(&mut self) {
        while self.peek().is_some_and(|b| b.is_ascii_whitespace()) {
            self.pos += 1;
        }
    }

    fn tok(&mut self, tok: &str) -> bool {
        self.ws();
        let hit = self.rest().starts_with(tok);
        if hit {
            self.pos += tok.len();
        }
        hit
    }

    /// A one-character operator that is not the start of `not`.
    fn op(&mut self, tok: &str, not: &str) -> bool {
        self.ws();
        !self.rest().starts_with(not) && self.tok(tok)
    }

    /// Consumes a keyword such as `PTR` (any case).
    fn word(&mut self, word: &str) -> bool {
        self.ws();
        let (w, end) = self.ident();
        let hit = w.eq_ignore_ascii_case(word);
        if hit {
            self.pos = end;
        }
        hit
    }

    fn ident(&self) -> (&'a str, usize) {
        let len = self.rest().bytes().take_while(|&b| is_ident(b)).count();
        (&self.rest()[..len], self.pos + len)
    }

    fn or(&mut self) -> Res {
        let mut left = self.and()?;
        while self.tok("||") {
            let known = left.v != 0;
            self.skip += known as usize;
            let right = self.and()?;
            self.skip -= known as usize;
            left = bool_val(known || right.v != 0);
        }
        Ok(left)
    }

    fn and(&mut self) -> Res {
        let mut left = self.bit_or()?;
        while self.tok("&&") {
            let known = left.v == 0;
            self.skip += known as usize;
            let right = self.bit_or()?;
            self.skip -= known as usize;
            left = bool_val(!known && right.v != 0);
        }
        Ok(left)
    }

    fn bit_or(&mut self) -> Res {
        let mut left = self.bit_xor()?;
        while self.op("|", "||") {
            left = Value::num(left.v | self.bit_xor()?.v);
        }
        Ok(left)
    }

    fn bit_xor(&mut self) -> Res {
        let mut left = self.bit_and()?;
        while self.tok("^") {
            left = Value::num(left.v ^ self.bit_and()?.v);
        }
        Ok(left)
    }

    fn bit_and(&mut self) -> Res {
        let mut left = self.equality()?;
        while self.op("&", "&&") {
            left = Value::num(left.v & self.equality()?.v);
        }
        Ok(left)
    }

    fn equality(&mut self) -> Res {
        let mut left = self.relation()?;
        loop {
            let eq = if self.tok("!=") || self.tok("<>") {
                false
            } else if self.tok("==") || self.tok("=") {
                true
            } else {
                return Ok(left);
            };
            let (a, b) = comparable(left, self.relation()?);
            left = bool_val((a == b) == eq);
        }
    }

    fn relation(&mut self) -> Res {
        let mut left = self.shift()?;
        loop {
            let cmp: fn(&i64, &i64) -> bool = if self.tok("<=") {
                i64::le
            } else if self.tok(">=") {
                i64::ge
            } else if self.op("<", "<>") {
                i64::lt
            } else if self.tok(">") {
                i64::gt
            } else {
                return Ok(left);
            };
            let (a, b) = comparable(left, self.shift()?);
            left = bool_val(cmp(&a, &b));
        }
    }

    fn shift(&mut self) -> Res {
        let mut left = self.sum()?;
        loop {
            if self.tok("<<") {
                left = Value::num(left.v.wrapping_shl((self.sum()?.v & 63) as u32));
            } else if self.tok(">>") {
                left = Value::num(left.v.wrapping_shr((self.sum()?.v & 63) as u32));
            } else {
                return Ok(left);
            }
        }
    }

    fn sum(&mut self) -> Res {
        let mut left = self.product()?;
        loop {
            if self.tok("+") {
                left = Value::num(left.v.wrapping_add(self.product()?.v));
            } else if self.tok("-") {
                left = Value::num(left.v.wrapping_sub(self.product()?.v));
            } else {
                return Ok(left);
            }
        }
    }

    fn product(&mut self) -> Res {
        let mut left = self.unary()?;
        loop {
            let div: fn(i64, i64) -> i64 = if self.tok("*") {
                left = Value::num(left.v.wrapping_mul(self.unary()?.v));
                continue;
            } else if self.tok("/") {
                i64::wrapping_div
            } else if self.tok("%") {
                i64::wrapping_rem
            } else {
                return Ok(left);
            };
            let d = self.unary()?.v;
            left = match d {
                0 if self.skip == 0 => return Err("Division by zero".into()),
                0 => Value::num(0),
                _ => Value::num(div(left.v, d)),
            };
        }
    }

    fn unary(&mut self) -> Res {
        // Signs are collected in a loop, so a long run of them does not recurse.
        let mut ops = Vec::new();
        loop {
            if self.tok("+") {
            } else if self.tok("-") {
                ops.push(b'-');
            } else if self.tok("~") {
                ops.push(b'~');
            } else if self.op("!", "!=") {
                ops.push(b'!');
            } else if self.word("signed") {
                ops.push(b's');
            } else {
                break;
            }
        }
        let mut v = self.primary()?;
        for op in ops.into_iter().rev() {
            v = Value::num(match op {
                b'-' => v.v.wrapping_neg(),
                b'~' => !v.v,
                b's' => v.as_signed(),
                _ => (v.v == 0) as i64,
            });
        }
        Ok(v)
    }

    fn primary(&mut self) -> Res {
        // Every nested construct comes through here.
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return Err("Expression is nested too deeply".into());
        }
        let v = self.primary_inner()?;
        self.depth -= 1;
        Ok(v)
    }

    fn primary_inner(&mut self) -> Res {
        self.ws();
        if self.tok("(") {
            let v = self.or()?;
            return if self.tok(")") { Ok(v) } else { Err("Expected )".into()) };
        }
        match self.peek() {
            None => return Err("Expected a value".into()),
            Some(b'\'') => {
                let b = self.src.as_bytes();
                let Some((&ch, b'\'')) = b.get(self.pos + 1).zip(b.get(self.pos + 2).copied()) else {
                    return Err("Unterminated char literal".into());
                };
                self.pos += 3;
                return Ok(Value::num(ch as i64));
            }
            Some(b'[') => return self.memory(None, None),
            Some(b'$') => {
                let digits = self.rest()[1..].bytes().take_while(u8::is_ascii_hexdigit).count();
                let v = i64::from_str_radix(&self.rest()[1..1 + digits], 16)
                    .map_err(|_| format!("Invalid number '{}'", self.rest()))?;
                self.pos += 1 + digits;
                return Ok(Value::num(v));
            }
            Some(b) if !is_ident(b) => return Err(format!("Unexpected token '{}'", self.rest())),
            _ => {}
        }
        let (raw, end) = self.ident();
        let start = self.pos;
        self.pos = end;
        if raw.as_bytes()[0].is_ascii_digit() {
            return parse_number(raw).map(Value::num).ok_or_else(|| format!("Invalid number '{raw}'"));
        }
        let size = match raw.to_ascii_uppercase().as_str() {
            "BYTE" | "MEM" | "B." => 1,
            "WORD" | "W." => 2,
            "DWORD" => 4,
            _ => 0,
        };
        if size > 0 {
            return self.sized(size);
        }
        if raw.eq_ignore_ascii_case("offset") {
            self.ws();
            let (name, end) = self.ident();
            let sym = self.cpu.symbol(name).ok_or_else(|| format!("Unknown name '{name}'"))?;
            self.pos = end;
            return Ok(Value::num(sym.offset as i64));
        }
        if let Some(reg) = self.cpu.reg_value(raw) {
            // `ES:[BX]`
            if reg.bits == 16 && self.tok(":") {
                return self.memory(None, Some(reg.v as u16));
            }
            return Ok(reg);
        }
        if let Some(sym) = self.cpu.symbol(raw) {
            return match sym.kind.as_str() {
                "equ" => Ok(Value::num(sym.value.unwrap_or(0))),
                "var" if self.tok("[") => {
                    let (index, _) = self.address()?;
                    let off = sym.offset.wrapping_add(index as u16);
                    Ok(self.cpu.mem_value(sym.segment, off, sym.size))
                }
                "var" => Ok(self.cpu.mem_value(sym.segment, sym.offset, sym.size)),
                _ => Ok(Value::num(sym.offset as i64)),
            };
        }
        if let Some(v) = parse_number(raw) {
            return Ok(Value::num(v));
        }
        self.pos = start;
        Err(format!("Unknown name '{raw}'"))
    }

    /// After `byte`/`word`/`dword`: optional `ptr`, then memory or a variable.
    fn sized(&mut self, size: u8) -> Res {
        self.word("ptr");
        self.ws();
        if self.peek() == Some(b'[') {
            return self.memory(Some(size), None);
        }
        let v = self.primary()?;
        match v.place {
            Some(Place::Mem { seg, off }) => Ok(self.cpu.mem_value(seg, off, size)),
            _ => Err("Expected memory after the size".into()),
        }
    }

    /// `[...]` with an optional segment, inside (`[ES:DI]`) or before (`ES:[DI]`) the brackets.
    /// Without a size it is that of the variable in the address, or a byte.
    fn memory(&mut self, size: Option<u8>, seg: Option<u16>) -> Res {
        if !self.tok("[") {
            return Err("Expected [".into());
        }
        // `[0700:0100]`: both parts are hex without a suffix, as the emulator windows show them.
        if let Some((s, o, len)) = self.hex_pair() {
            self.pos += len;
            return Ok(self.cpu.mem_value(s, o, size.unwrap_or(1)));
        }
        let before = self.pos;
        self.ws();
        let (word, end) = self.ident();
        let mut seg = seg;
        let named = self.cpu.reg_value(word).filter(|r| r.bits == 16).map(|r| r.v as u16).or_else(|| hex16(word));
        self.pos = end;
        if named.is_some() && self.tok(":") {
            seg = named;
        } else {
            self.pos = before;
        }
        let (off, ctx) = self.address()?;
        let size = size.or(ctx.size).unwrap_or(1);
        if seg.is_none() && !ctx.uses_name && off > 0xFFFF {
            // Physical address, shown as the segment and offset that reach it.
            let p = (off & 0xF_FFFF) as usize;
            return Ok(self.cpu.mem_value((p >> 4) as u16, (p & 0xF) as u16, size));
        }
        let r = &self.cpu.regs;
        let seg = seg.unwrap_or(if ctx.uses_bp { r.ss } else { r.ds });
        Ok(self.cpu.mem_value(seg, off as u16, size))
    }

    fn hex_pair(&self) -> Option<(u16, u16, usize)> {
        let close = self.rest().find(']')?;
        let (s, o) = self.rest()[..close].split_once(':')?;
        let hex = |t: &str| {
            let t = t.trim();
            hex16(t).filter(|_| self.cpu.reg_value(t).is_none() && self.cpu.symbol(t).is_none())
        };
        Some((hex(s)?, hex(o)?, close + 1))
    }

    /// Offset up to and including `]`.
    fn address(&mut self) -> Result<(i64, AddrCtx), String> {
        let mut ctx = AddrCtx::default();
        let mut total = 0i64;
        let mut sign = if self.tok("-") { -1 } else { 1 };
        loop {
            self.ws();
            let (word, end) = self.ident();
            let sym = self.cpu.symbol(word).filter(|s| s.kind == "var");
            let term = if let Some(sym) = sym.filter(|_| self.cpu.reg_value(word).is_none()) {
                self.pos = end;
                ctx.uses_name = true;
                ctx.size = Some(sym.size);
                sym.offset as i64
            } else {
                ctx.uses_bp |= word.eq_ignore_ascii_case("bp");
                ctx.uses_name |= self.cpu.reg_value(word).is_some();
                self.product()?.v
            };
            total = total.wrapping_add(term.wrapping_mul(sign));
            sign = if self.tok("+") {
                1
            } else if self.tok("-") {
                -1
            } else if self.tok("]") {
                return Ok((total, ctx));
            } else {
                return Err("Expected ]".into());
            };
        }
    }
}

/// Part of an address as the emulator windows show it: hex with or without a prefix or suffix.
fn hex16(t: &str) -> Option<u16> {
    let body = t.strip_prefix("0x").or(t.strip_prefix("0X")).unwrap_or(t);
    let body = body.strip_suffix(['h', 'H']).unwrap_or(body);
    if body.starts_with('+') {
        return None;
    }
    u16::from_str_radix(body, 16).ok()
}

/// `0x1F`, `1Fh`, `1010b`, `17o`, `17q`, `31`, `31d`.
fn parse_number(t: &str) -> Option<i64> {
    let lower = t.to_ascii_lowercase();
    if let Some(hex) = lower.strip_prefix("0x") {
        return i64::from_str_radix(hex, 16).ok();
    }
    let digits = |s: &str, radix| (!s.is_empty()).then(|| i64::from_str_radix(s, radix).ok()).flatten();
    if let Some(body) = lower.strip_suffix('h') {
        return digits(body, 16);
    }
    if let Some(v) = lower.strip_suffix('b').and_then(|b| digits(b, 2)) {
        return Some(v);
    }
    if let Some(v) = lower.strip_suffix(['o', 'q']).and_then(|b| digits(b, 8)) {
        return Some(v);
    }
    digits(lower.strip_suffix('d').unwrap_or(&lower), 10)
}

/// Physical address of `0700:0100`, `0x7100` or `7100h`.
pub fn parse_mem_ref(raw: &str) -> Option<usize> {
    match raw.trim().split_once(':') {
        Some((s, o)) => Some(phys_addr(hex16(s.trim())?, hex16(o.trim())?)),
        None => parse_number(raw.trim()).and_then(|v| usize::try_from(v).ok()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembler::assemble;

    fn cpu(src: &str) -> Cpu8086 {
        let asm = assemble(src);
        assert!(asm.ok, "{:?}", asm.errors);
        let mut cpu = Cpu8086::new();
        cpu.load_program(&asm);
        cpu
    }

    fn num(cpu: &Cpu8086, e: &str) -> i64 {
        cpu.eval(e).unwrap_or_else(|m| panic!("{e}: {m}")).v
    }

    #[test]
    fn registers_flags_and_numbers() {
        let mut c = Cpu8086::new();
        c.regs.ax = 0x1234;
        c.regs.flags = 0x0041;
        assert_eq!(num(&c, "ax"), 0x1234);
        assert_eq!(num(&c, "AH * 100h + al"), 0x1234);
        assert_eq!(num(&c, "ZF && CF && !SF"), 1);
        for (e, v) in [("0FFh", 255), ("0x1f", 31), ("1010b", 10), ("17o", 15), ("'A'", 65), ("10d", 10), ("$FF", 255), ("FFh", 255)] {
            assert_eq!(num(&c, e), v, "{e}");
        }
        assert_eq!(num(&c, "2 + 3 * 4 - 10 / 3"), 11);
        assert_eq!(num(&c, "(1 << 4) | 1 ^ 1"), 16);
        assert_eq!(num(&c, "AX=1234h"), 1);
    }

    #[test]
    fn overflow_does_not_wrap_or_panic() {
        let mut c = Cpu8086::new();
        c.regs.ax = 0xFFFF;
        assert_eq!(num(&c, "AX + 1"), 0x10000);
        assert_eq!(num(&c, "AX + 1 == 0"), 0);
        assert_eq!(num(&c, "9223372036854775807 + 1"), i64::MIN);
        assert_eq!(num(&c, "(-9223372036854775807 - 1) / -1"), i64::MIN);
        assert_eq!(num(&c, "1 << 64"), 1);
        assert!(c.eval("99999999999999999999").is_err());
    }

    #[test]
    fn signed_and_unsigned_comparisons() {
        let mut c = Cpu8086::new();
        c.regs.ax = 0xFFF0; // -16 or 65520
        assert_eq!(num(&c, "AX > 100"), 1);
        assert_eq!(num(&c, "AX == -16"), 1);
        assert_eq!(num(&c, "AX < -5"), 1);
        assert_eq!(num(&c, "-5 > AX"), 1);
        assert_eq!(num(&c, "AX < 0"), 0);
        assert_eq!(num(&c, "signed AX < 0"), 1);
        assert_eq!(num(&c, "AL == -16 && AL == 0F0h"), 1);
        assert_eq!(c.describe("AL").unwrap(), "F0h (240, -16)");
    }

    #[test]
    fn division_by_zero_is_an_error_unless_short_circuited() {
        let mut c = Cpu8086::new();
        c.regs.cx = 0;
        assert_eq!(c.eval("10 / CX").unwrap_err(), "Division by zero");
        assert_eq!(c.eval("10 % CX").unwrap_err(), "Division by zero");
        assert_eq!(num(&c, "CX != 0 && 10 / CX == 2"), 0);
        assert_eq!(num(&c, "CX == 0 || 10 / CX == 2"), 1);
        assert!(c.check_expr("10 / CX").is_ok(), "only wrong at run time");
    }

    #[test]
    fn memory_uses_the_right_segment_and_wraps() {
        let mut c = Cpu8086::new();
        (c.regs.ds, c.regs.ss, c.regs.es) = (0x1000, 0x2000, 0x3000);
        (c.regs.bx, c.regs.bp, c.regs.si) = (0x10, 0x20, 0x4);
        c.ram[0x10012] = 0x34;
        c.ram[0x10013] = 0x12;
        c.ram[0x20024] = 0x77;
        c.ram[0x30010] = 0x55;
        assert_eq!(num(&c, "word ptr [BX+2]"), 0x1234);
        assert_eq!(num(&c, "byte ptr [BX + 2]"), 0x34);
        assert_eq!(num(&c, "w.[bx+2]"), 0x1234);
        assert_eq!(num(&c, "[BP+SI]"), 0x77);
        assert_eq!(num(&c, "[DS:SI+0Eh]"), 0x34);
        assert_eq!(num(&c, "ES:[BX]"), 0x55);
        assert_eq!(num(&c, "[ES:BX]"), 0x55);
        assert_eq!(num(&c, "[3000:0010]"), 0x55);
        assert_eq!(num(&c, "[3000h:BX]"), 0x55);
        assert_eq!(num(&c, "[30010h]"), 0x55);
        // Offsets wrap inside the segment, also between the two bytes of a word.
        c.regs.bx = 0xFFFF;
        c.ram[0x1FFFF] = 0xCD;
        c.ram[0x10000] = 0xAB;
        assert_eq!(num(&c, "word ptr [BX]"), 0xABCD);
        assert_eq!(num(&c, "[BX+1]"), 0xAB);
        assert_eq!(num(&c, "[-1]"), 0xCD);
        // The last segment wraps to the start of memory.
        c.regs.ds = 0xFFFF;
        c.ram[0] = 0x99;
        assert_eq!(num(&c, "[10h]"), 0x99);
    }

    #[test]
    fn program_names() {
        let c = cpu("org 100h\nstart: mov ax, 1\nret\ncount dw 1234h\narr db 5, 6, 7\nmsg db 'hi'\nlimit equ 9\n");
        assert_eq!(num(&c, "count"), 0x1234);
        assert_eq!(num(&c, "byte ptr count"), 0x34);
        assert_eq!(num(&c, "arr[2]"), 7);
        // The variable gives the size when none is written: `count` is a word here.
        assert_eq!(num(&c, "[count]"), 0x1234);
        assert_eq!(num(&c, "[arr+1]"), 6);
        assert_eq!(num(&c, "offset arr"), num(&c, "offset count") + 2);
        assert_eq!(num(&c, "LIMIT"), 9);
        assert_eq!(num(&c, "IP == start"), 1);
        assert_eq!(c.describe("arr").unwrap(), "{5, 6, 7}");
        assert_eq!(c.describe("count").unwrap(), "1234h (4660)");
        assert_eq!(c.describe("msg").unwrap(), "\"hi\"");
    }

    #[test]
    fn assignment_checks_range_and_place() {
        let mut c = cpu("org 100h\nret\ncount dw 1\n");
        assert_eq!(c.assign("count", "0FFFFh").unwrap().v, 0xFFFF);
        assert_eq!(c.assign("AH", "-1").unwrap().v, 0xFF);
        assert_eq!(c.regs.ax, 0xFF00);
        assert_eq!(c.assign("CF", "1").unwrap().v, 1);
        assert_eq!(c.assign("AL", "256").unwrap_err(), "256 does not fit in 8 bits");
        assert_eq!(c.assign("AX + 1", "2").unwrap_err(), "'AX + 1' cannot be changed");
        assert!(c.assign("AX", "").is_err());
    }

    #[test]
    fn bad_input_is_an_error_never_a_panic() {
        let c = Cpu8086::new();
        for e in [
            "", " ", "AX ==", "(AX", "[BX", "[", "AX BX", "nosuch", "12x", "'a", "''", "word ptr AX", "word", "$", "$zz",
            "AX = = 1", "ğ", "'ğ'", "[ğ]", "ES:", "ES:BX", "offset", "offset AX", "signed", "0x", "h", "!=", "[]", "[:]",
        ] {
            assert!(c.eval(e).is_err(), "{e:?} was accepted");
            assert!(c.check_expr(e).is_err(), "{e:?} passed the check");
        }
        for e in ["(", "[", "-", "!", "word ", "byte[", "signed ", "1+(", "[BX+"] {
            assert!(c.eval(&e.repeat(50_000)).is_err());
        }
        // Every short mix of tokens must return.
        let toks = ["AX", "[", "]", "(", ")", "+", "-", "*", "/", "word", "ptr", ":", "DS", "1", "'", "ş", "&&", "|", "$"];
        for a in toks {
            for b in toks {
                for d in toks {
                    let _ = c.eval(&format!("{a}{b}{d}"));
                    let _ = c.eval(&format!("{a} {b} {d} AX"));
                }
            }
        }
    }

    #[test]
    fn memory_references() {
        assert_eq!(parse_mem_ref("0700:0100"), Some(0x7100));
        assert_eq!(parse_mem_ref("0x7100"), Some(0x7100));
        assert_eq!(parse_mem_ref("7100h"), Some(0x7100));
        assert_eq!(parse_mem_ref("FFFF:0010"), Some(0));
        assert_eq!(parse_mem_ref("zz:1"), None);
    }
}

use super::expr::{evaluate_expression, ExprContext, SymbolKind};
use super::lexer::{Token, TokenKind};

pub type Reg8 = u8;
pub type Reg16 = u8;
pub type SegReg = u8;

fn reg8_code(upper: &str) -> Option<Reg8> {
    match upper {
        "AL" => Some(0),
        "CL" => Some(1),
        "DL" => Some(2),
        "BL" => Some(3),
        "AH" => Some(4),
        "CH" => Some(5),
        "DH" => Some(6),
        "BH" => Some(7),
        _ => None,
    }
}

fn reg16_code(upper: &str) -> Option<Reg16> {
    match upper {
        "AX" => Some(0),
        "CX" => Some(1),
        "DX" => Some(2),
        "BX" => Some(3),
        "SP" => Some(4),
        "BP" => Some(5),
        "SI" => Some(6),
        "DI" => Some(7),
        _ => None,
    }
}

fn segreg_code(upper: &str) -> Option<SegReg> {
    match upper {
        "ES" => Some(0),
        "CS" => Some(1),
        "SS" => Some(2),
        "DS" => Some(3),
        _ => None,
    }
}

fn seg_prefix_byte(seg: SegReg) -> u8 {
    match seg {
        0 => 0x26, // ES
        1 => 0x2e, // CS
        2 => 0x36, // SS
        3 => 0x3e, // DS
        _ => 0x3e,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BaseReg {
    Bx,
    Bp,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IndexReg {
    Si,
    Di,
}

#[derive(Debug, Clone)]
pub struct MemOperand {
    pub size: Option<u8>,
    pub seg_override: Option<SegReg>,
    pub base: Option<BaseReg>,
    pub index: Option<IndexReg>,
    pub disp_expr_tokens: Vec<Token>,
    pub disp_value: i64,
    pub disp_resolved: bool,
    pub is_direct_only: bool,
    pub sym_size: Option<u8>,
}

#[derive(Debug, Clone)]
pub enum ParsedOperand {
    Reg8 {
        reg: Reg8,
        name: String,
    },
    Reg16 {
        reg: Reg16,
        name: String,
    },
    SegReg {
        reg: SegReg,
        name: String,
    },
    Mem(MemOperand),
    Imm {
        size: Option<u8>,
        value: i64,
        resolved: bool,
        is_relocatable_seg: bool,
        reloc_segment_name: Option<String>,
        tokens: Vec<Token>,
    },
    FarPtr {
        seg_value: u16,
        off_value: u16,
        resolved: bool,
    },
}

#[derive(Debug, Clone)]
pub struct EncodeOutput {
    pub bytes: Vec<u8>,
    pub reloc_byte_offsets: Vec<usize>,
    pub error: Option<String>,
}

impl EncodeOutput {
    fn ok(bytes: Vec<u8>) -> Self {
        Self {
            bytes,
            reloc_byte_offsets: Vec::new(),
            error: None,
        }
    }

    fn ok_reloc(bytes: Vec<u8>, reloc_byte_offsets: Vec<usize>) -> Self {
        Self {
            bytes,
            reloc_byte_offsets,
            error: None,
        }
    }

    fn err(msg: impl Into<String>) -> Self {
        Self {
            bytes: Vec::new(),
            reloc_byte_offsets: Vec::new(),
            error: Some(msg.into()),
        }
    }
}

#[inline]
fn mod_rm_byte(mod_bits: u8, reg: u8, rm: u8) -> u8 {
    ((mod_bits & 3) << 6) | ((reg & 7) << 3) | (rm & 7)
}

#[inline]
fn lo(v: i64) -> u8 {
    (v & 0xff) as u8
}

#[inline]
fn hi(v: i64) -> u8 {
    ((v >> 8) & 0xff) as u8
}

#[inline]
pub fn s8(v: i64) -> i16 {
    let x = (v & 0xff) as i16;
    if x >= 0x80 {
        x - 0x100
    } else {
        x
    }
}

#[inline]
pub fn s16(v: i64) -> i32 {
    let x = (v & 0xffff) as i32;
    if x >= 0x8000 {
        x - 0x10000
    } else {
        x
    }
}

#[inline]
fn fits_signed8(v: i64) -> bool {
    let sv = s16(v);
    (-128..=127).contains(&sv)
}

pub fn is_register_name(upper: &str) -> bool {
    reg8_code(upper).is_some() || reg16_code(upper).is_some() || segreg_code(upper).is_some()
}

fn has_standalone_reg(tokens: &[Token]) -> bool {
    let mut depth: usize = 0;
    for (idx, tok) in tokens.iter().enumerate() {
        match tok.kind {
            TokenKind::LParen | TokenKind::LBracket => depth += 1,
            TokenKind::RParen | TokenKind::RBracket => depth = depth.saturating_sub(1),
            TokenKind::Ident if depth == 0 && is_register_name(&tok.upper) => {
                let prev_ok = idx == 0
                    || matches!(tokens[idx - 1].kind, TokenKind::Plus | TokenKind::Minus);
                let next_ok = idx + 1 >= tokens.len()
                    || matches!(tokens[idx + 1].kind, TokenKind::Plus | TokenKind::Minus);
                if prev_ok && next_ok {
                    return true;
                }
            }
            _ => {}
        }
    }
    false
}

pub fn parse_operand(tokens: &[Token], ctx: &ExprContext) -> Result<ParsedOperand, String> {
    if tokens.is_empty() {
        return Err("Empty operand".to_string());
    }

    let mut i = 0;
    let mut explicit_size: Option<u8> = None;
    let mut seg_override: Option<SegReg> = None;

    // Parse leading size override (`BYTE PTR`, `WORD PTR`, `DWORD PTR`, bare `BYTE`/`WORD`/`DWORD`
    // before `[` or `SEG:`, `b.`, `w.`, `d.`) and segment override (`ES:`, `CS:`, `SS:`, `DS:`), in either order.
    while i < tokens.len() {
        let t = &tokens[i];
        if t.kind == TokenKind::Ident
            && (t.upper == "BYTE"
                || t.upper == "WORD"
                || t.upper == "DWORD"
                || t.upper == "QWORD"
                || t.upper == "TBYTE")
            && i + 1 < tokens.len()
        {
            let next = &tokens[i + 1];
            let has_ptr = next.kind == TokenKind::Ident && next.upper == "PTR";
            let bare_mem = next.kind == TokenKind::LBracket
                || (next.kind == TokenKind::Ident
                    && segreg_code(&next.upper).is_some()
                    && i + 2 < tokens.len()
                    && tokens[i + 2].kind == TokenKind::Colon);
            if has_ptr || bare_mem {
                explicit_size = Some(match t.upper.as_str() {
                    "BYTE" => 1,
                    "WORD" => 2,
                    "DWORD" => 4,
                    "QWORD" => 8,
                    _ => 10,
                });
                i += if has_ptr { 2 } else { 1 };
                continue;
            }
        }
        if t.kind == TokenKind::Ident
            && (t.upper == "B" || t.upper == "W" || t.upper == "D")
            && i + 1 < tokens.len()
            && tokens[i + 1].kind == TokenKind::Dot
        {
            explicit_size = Some(match t.upper.as_str() {
                "B" => 1,
                "W" => 2,
                _ => 4,
            });
            i += 2;
            continue;
        }
        if t.kind == TokenKind::Ident
            && (t.upper == "NEAR" || t.upper == "SHORT" || t.upper == "FAR")
            && i + 1 < tokens.len()
            && tokens[i + 1].kind == TokenKind::Ident
            && tokens[i + 1].upper == "PTR"
        {
            if t.upper == "FAR" {
                explicit_size = Some(4);
            }
            i += 2;
            continue;
        }
        if t.kind == TokenKind::Ident
            && segreg_code(&t.upper).is_some()
            && i + 1 < tokens.len()
            && tokens[i + 1].kind == TokenKind::Colon
        {
            seg_override = segreg_code(&t.upper);
            i += 2;
            continue;
        }
        break;
    }

    let rest = &tokens[i..];
    if rest.is_empty() {
        return Err("Incomplete operand".to_string());
    }

    // Single register
    if rest.len() == 1 && rest[0].kind == TokenKind::Ident {
        let u = rest[0].upper.as_str();
        if let Some(r) = reg8_code(u) {
            return Ok(ParsedOperand::Reg8 {
                reg: r,
                name: rest[0].upper.clone(),
            });
        }
        if let Some(r) = reg16_code(u) {
            return Ok(ParsedOperand::Reg16 {
                reg: r,
                name: rest[0].upper.clone(),
            });
        }
        if let Some(r) = segreg_code(u) {
            return Ok(ParsedOperand::SegReg {
                reg: r,
                name: rest[0].upper.clone(),
            });
        }
    }

    // Far pointer literal `seg:off` (e.g. `0F000h:0FFF0h`)
    if seg_override.is_none() {
        let mut colon_depth: i32 = 0;
        let mut colon_idx: Option<usize> = None;
        for (k, tok) in rest.iter().enumerate() {
            if tok.kind == TokenKind::LParen || tok.kind == TokenKind::LBracket {
                colon_depth += 1;
            } else if tok.kind == TokenKind::RParen || tok.kind == TokenKind::RBracket {
                colon_depth -= 1;
            } else if tok.kind == TokenKind::Colon && colon_depth == 0 {
                colon_idx = Some(k);
                break;
            }
        }
        if let Some(cidx) = colon_idx {
            if cidx > 0 {
                let seg_res = evaluate_expression(&rest[..cidx], ctx);
                let off_res = evaluate_expression(&rest[cidx + 1..], ctx);
                return Ok(ParsedOperand::FarPtr {
                    seg_value: (seg_res.value & 0xffff) as u16,
                    off_value: (off_res.value & 0xffff) as u16,
                    resolved: seg_res.resolved && off_res.resolved,
                });
            }
        }
    }

    // Check if operand contains memory brackets `[...]` (including `var[bx]`, `[bx][si]`, `[bx+si+4]`)
    // or bracketless register addressing (`var+si`, `bx+si`, `var+bx+4`),
    // unless `OFFSET` is present (e.g. `OFFSET t2[2]`, which is an immediate offset expression).
    let has_offset = rest
        .iter()
        .any(|t| t.kind == TokenKind::Ident && t.upper == "OFFSET");
    let has_bracket = rest.iter().any(|t| t.kind == TokenKind::LBracket);
    if !has_offset && (has_bracket || has_standalone_reg(rest)) {
        let mut base: Option<BaseReg> = None;
        let mut index: Option<IndexReg> = None;
        let mut disp_tokens: Vec<Token> = Vec::new();
        let mut sym_size: Option<u8> = None;

        let mut in_bracket = false;
        let mut groups: Vec<Vec<Token>> = Vec::new();
        let mut current: Vec<Token> = Vec::new();

        for tok in rest {
            if tok.kind == TokenKind::LBracket {
                if in_bracket {
                    return Err("Nested brackets are invalid".to_string());
                }
                if !current.is_empty() {
                    groups.push(std::mem::take(&mut current));
                }
                in_bracket = true;
            } else if tok.kind == TokenKind::RBracket {
                if !in_bracket {
                    return Err("Unmatched ]".to_string());
                }
                in_bracket = false;
                groups.push(std::mem::take(&mut current));
            } else {
                current.push(tok.clone());
            }
        }
        if in_bracket {
            return Err("Unclosed [".to_string());
        }
        if !current.is_empty() {
            groups.push(current);
        }

        let mut pending_sign: Option<bool> = None;
        for grp in &groups {
            let mut idx = 0;
            let mut is_plus = pending_sign.take().unwrap_or(true);
            while idx < grp.len() {
                let t = &grp[idx];
                if t.kind == TokenKind::Plus {
                    is_plus = true;
                    pending_sign = Some(true);
                    idx += 1;
                    continue;
                }
                if t.kind == TokenKind::Minus {
                    is_plus = false;
                    pending_sign = Some(false);
                    idx += 1;
                    continue;
                }
                pending_sign = None;

                let next_is_term_end = idx + 1 >= grp.len()
                    || grp[idx + 1].kind == TokenKind::Plus
                    || grp[idx + 1].kind == TokenKind::Minus;

                if t.kind == TokenKind::Ident && next_is_term_end {
                    if (t.upper == "BX" || t.upper == "BP") && is_plus {
                        if base.is_some() {
                            return Err(format!("Duplicate base register {}", t.upper));
                        }
                        base = Some(if t.upper == "BX" {
                            BaseReg::Bx
                        } else {
                            BaseReg::Bp
                        });
                        idx += 1;
                        continue;
                    }
                    if (t.upper == "SI" || t.upper == "DI") && is_plus {
                        if index.is_some() {
                            return Err(format!("Duplicate index register {}", t.upper));
                        }
                        index = Some(if t.upper == "SI" {
                            IndexReg::Si
                        } else {
                            IndexReg::Di
                        });
                        idx += 1;
                        continue;
                    }
                    if is_register_name(&t.upper) {
                        return Err(format!(
                            "Invalid index/base register '{}' in memory operand",
                            t.upper
                        ));
                    }
                }

                if !disp_tokens.is_empty() || !is_plus {
                    let sign_text = if is_plus { "+" } else { "-" };
                    disp_tokens.push(Token {
                        kind: if is_plus {
                            TokenKind::Plus
                        } else {
                            TokenKind::Minus
                        },
                        text: sign_text.to_string(),
                        upper: sign_text.to_string(),
                        num_value: None,
                        column: t.column,
                    });
                }

                let mut depth: usize = 0;
                while idx < grp.len() {
                    let cur = &grp[idx];
                    if cur.kind == TokenKind::LParen {
                        depth += 1;
                    } else if cur.kind == TokenKind::RParen && depth > 0 {
                        depth -= 1;
                    }
                    if depth == 0 && (cur.kind == TokenKind::Plus || cur.kind == TokenKind::Minus) {
                        break;
                    }
                    disp_tokens.push(cur.clone());
                    idx += 1;
                }
            }
        }

        if pending_sign.is_some() {
            return Err("Incomplete memory operand".to_string());
        }

        let mut disp_value = 0i64;
        let mut disp_resolved = true;
        if !disp_tokens.is_empty() {
            let expr_res = evaluate_expression(&disp_tokens, ctx);
            disp_value = expr_res.value;
            disp_resolved = expr_res.resolved;
            if let Some(ref sym) = expr_res.referenced_symbol {
                if sym.kind == SymbolKind::Var {
                    sym_size = Some(sym.size);
                }
            }
        }

        let is_direct_only = base.is_none() && index.is_none();
        return Ok(ParsedOperand::Mem(MemOperand {
            size: explicit_size.or(sym_size),
            seg_override,
            base,
            index,
            disp_expr_tokens: disp_tokens,
            disp_value,
            disp_resolved,
            is_direct_only,
            sym_size,
        }));
    }

    // No brackets: evaluate as expression and check if it's a bare variable memory reference
    let expr_res = evaluate_expression(rest, ctx);
    if expr_res.is_memory_ref_candidate {
        if let Some(ref sym) = expr_res.referenced_symbol {
            if sym.kind == SymbolKind::Var {
                return Ok(ParsedOperand::Mem(MemOperand {
                    size: explicit_size.or(Some(sym.size)),
                    seg_override,
                    base: None,
                    index: None,
                    disp_expr_tokens: rest.to_vec(),
                    disp_value: expr_res.value,
                    disp_resolved: expr_res.resolved,
                    is_direct_only: true,
                    sym_size: Some(sym.size),
                }));
            }
        }
    }

    // Explicit segment override or size override on an unresolved or label memory operand (e.g. `CS:var` in pass 1)
    if seg_override.is_some() || explicit_size.is_some() {
        return Ok(ParsedOperand::Mem(MemOperand {
            size: explicit_size,
            seg_override,
            base: None,
            index: None,
            disp_expr_tokens: rest.to_vec(),
            disp_value: expr_res.value,
            disp_resolved: expr_res.resolved,
            is_direct_only: true,
            sym_size: None,
        }));
    }

    Ok(ParsedOperand::Imm {
        size: explicit_size,
        value: expr_res.value,
        resolved: expr_res.resolved,
        is_relocatable_seg: expr_res.is_relocatable_seg,
        reloc_segment_name: expr_res.reloc_segment_name,
        tokens: rest.to_vec(),
    })
}

fn encode_mem_modrm(reg_field: u8, mem: &MemOperand, is_pass1: bool) -> (u8, Vec<u8>) {
    if mem.base.is_none() && mem.index.is_none() {
        // Direct addressing: mod=00, rm=110 (6) + disp16
        return (
            mod_rm_byte(0, reg_field, 6),
            vec![lo(mem.disp_value), hi(mem.disp_value)],
        );
    }

    let rm: u8 = match (mem.base, mem.index) {
        (Some(BaseReg::Bx), Some(IndexReg::Si)) => 0,
        (Some(BaseReg::Bx), Some(IndexReg::Di)) => 1,
        (Some(BaseReg::Bp), Some(IndexReg::Si)) => 2,
        (Some(BaseReg::Bp), Some(IndexReg::Di)) => 3,
        (None, Some(IndexReg::Si)) => 4,
        (None, Some(IndexReg::Di)) => 5,
        (Some(BaseReg::Bp), None) => 6,
        (Some(BaseReg::Bx), None) => 7,
        (None, None) => 6,
    };

    let has_disp_tokens = !mem.disp_expr_tokens.is_empty();

    if !mem.disp_resolved && is_pass1 {
        return (mod_rm_byte(2, reg_field, rm), vec![0, 0]);
    }

    let sv = s16(mem.disp_value);

    // Rule 5: [BP] with zero displacement MUST encode as mod=01, rm=110, disp8=00
    if rm == 6 && sv == 0 {
        return (mod_rm_byte(1, reg_field, 6), vec![0x00]);
    }

    if !has_disp_tokens || sv == 0 {
        return (mod_rm_byte(0, reg_field, rm), Vec::new());
    }

    if (-128..=127).contains(&sv) {
        return (mod_rm_byte(1, reg_field, rm), vec![lo(sv as i64)]);
    }

    (
        mod_rm_byte(2, reg_field, rm),
        vec![lo(mem.disp_value), hi(mem.disp_value)],
    )
}

fn emit_with_seg_prefix(
    mem: Option<&MemOperand>,
    body: Vec<u8>,
    reloc_offsets: Vec<usize>,
) -> EncodeOutput {
    if let Some(m) = mem {
        if let Some(seg) = m.seg_override {
            let mut bytes = Vec::with_capacity(body.len() + 1);
            bytes.push(seg_prefix_byte(seg));
            bytes.extend_from_slice(&body);
            let shifted = reloc_offsets.into_iter().map(|o| o + 1).collect();
            return EncodeOutput::ok_reloc(bytes, shifted);
        }
    }
    EncodeOutput::ok_reloc(body, reloc_offsets)
}

fn zero_op_bytes(m: &str) -> Option<&'static [u8]> {
    match m {
        "NOP" => Some(&[0x90]),
        "HLT" => Some(&[0xf4]),
        "RET" | "RETN" => Some(&[0xc3]),
        "RETF" => Some(&[0xcb]),
        "IRET" => Some(&[0xcf]),
        "CLC" => Some(&[0xf8]),
        "STC" => Some(&[0xf9]),
        "CMC" => Some(&[0xf5]),
        "CLD" => Some(&[0xfc]),
        "STD" => Some(&[0xfd]),
        "CLI" => Some(&[0xfa]),
        "STI" => Some(&[0xfb]),
        "CBW" => Some(&[0x98]),
        "CWD" => Some(&[0x99]),
        "LAHF" => Some(&[0x9f]),
        "SAHF" => Some(&[0x9e]),
        "PUSHF" => Some(&[0x9c]),
        "POPF" => Some(&[0x9d]),
        "PUSHA" => Some(&[0x60]),
        "POPA" => Some(&[0x61]),
        "AAA" => Some(&[0x37]),
        "AAS" => Some(&[0x3f]),
        "DAA" => Some(&[0x27]),
        "DAS" => Some(&[0x2f]),
        "WAIT" | "FWAIT" => Some(&[0x9b]),
        "LOCK" => Some(&[0xf0]),
        "INTO" => Some(&[0xce]),
        "INT3" => Some(&[0xcc]),
        "XLAT" | "XLATB" => Some(&[0xd7]),
        "LEAVE" => Some(&[0xc9]),
        "MOVSB" => Some(&[0xa4]),
        "MOVSW" => Some(&[0xa5]),
        "CMPSB" => Some(&[0xa6]),
        "CMPSW" => Some(&[0xa7]),
        "SCASB" => Some(&[0xae]),
        "SCASW" => Some(&[0xaf]),
        "LODSB" => Some(&[0xac]),
        "LODSW" => Some(&[0xad]),
        "STOSB" => Some(&[0xaa]),
        "STOSW" => Some(&[0xab]),
        "INSB" => Some(&[0x6c]),
        "INSW" => Some(&[0x6d]),
        "OUTSB" => Some(&[0x6e]),
        "OUTSW" => Some(&[0x6f]),
        "REP" | "REPE" | "REPZ" => Some(&[0xf3]),
        "REPNE" | "REPNZ" => Some(&[0xf2]),
        "SALC" => Some(&[0xd6]),
        _ => None,
    }
}

fn alu_group_op(m: &str) -> Option<u8> {
    match m {
        "ADD" => Some(0),
        "OR" => Some(1),
        "ADC" => Some(2),
        "SBB" => Some(3),
        "AND" => Some(4),
        "SUB" => Some(5),
        "XOR" => Some(6),
        "CMP" => Some(7),
        _ => None,
    }
}

fn shift_group_op(m: &str) -> Option<u8> {
    match m {
        "ROL" => Some(0),
        "ROR" => Some(1),
        "RCL" => Some(2),
        "RCR" => Some(3),
        "SHL" | "SAL" => Some(4),
        "SHR" => Some(5),
        "SAR" => Some(7),
        _ => None,
    }
}

fn jcc_opcode(m: &str) -> Option<u8> {
    match m {
        "JO" => Some(0x70),
        "JNO" => Some(0x71),
        "JB" | "JNAE" | "JC" => Some(0x72),
        "JNB" | "JAE" | "JNC" => Some(0x73),
        "JE" | "JZ" => Some(0x74),
        "JNE" | "JNZ" => Some(0x75),
        "JBE" | "JNA" => Some(0x76),
        "JNBE" | "JA" => Some(0x77),
        "JS" => Some(0x78),
        "JNS" => Some(0x79),
        "JP" | "JPE" => Some(0x7a),
        "JNP" | "JPO" => Some(0x7b),
        "JL" | "JNGE" => Some(0x7c),
        "JNL" | "JGE" => Some(0x7d),
        "JLE" | "JNG" => Some(0x7e),
        "JNLE" | "JG" => Some(0x7f),
        _ => None,
    }
}

pub struct EncodeOptions {
    pub current_offset: u16,
    pub is_pass1: bool,
    pub force_wide_jump: bool,
    pub in_far_proc: bool,
    pub is_com: bool,
}

/// SEG x, a segment name, @DATA or @CODE (the last two also without a matching segment).
fn is_segment_value(op: &ParsedOperand) -> bool {
    matches!(op, ParsedOperand::Imm { is_relocatable_seg, tokens, .. }
        if *is_relocatable_seg || matches!(tokens.as_slice(), [t] if t.upper == "@DATA" || t.upper == "@CODE"))
}

fn format_tokens(tokens: &[Token]) -> String {
    tokens
        .iter()
        .map(|t| t.text.as_str())
        .collect::<Vec<_>>()
        .join(" ")
}

fn check_operand_resolved(
    op: &ParsedOperand,
    raw_tokens: &[Token],
    is_pass1: bool,
    label_context: bool,
) -> Result<(), String> {
    if is_pass1 {
        return Ok(());
    }
    let resolved = match op {
        ParsedOperand::Mem(m) => m.disp_resolved,
        ParsedOperand::Imm { resolved, .. } => *resolved,
        ParsedOperand::FarPtr { resolved, .. } => *resolved,
        _ => true,
    };
    if !resolved {
        let msg = if label_context {
            format!("cannot find label: {}", format_tokens(raw_tokens))
        } else {
            format!("undeclared identifier: {}", format_tokens(raw_tokens))
        };
        return Err(msg);
    }
    Ok(())
}

/// The message when `value` does not fit in `size` bytes. emu8086 v4.08 takes -128..255 for a byte
/// and -32768..65535 for a word. NOT gives a negative number here, so it may use the full width.
pub fn range_error(value: i64, size: u8, tokens: &[Token]) -> Option<String> {
    let max: i64 = if size == 1 { 0xff } else { 0xffff };
    let has_not = tokens
        .iter()
        .any(|t| t.kind == TokenKind::Tilde || (t.kind == TokenKind::Ident && t.upper == "NOT"));
    let min = if has_not { -max - 1 } else { -(max / 2) - 1 };
    if (min..=max).contains(&value) {
        return None;
    }
    Some(format!("Value is over {} bits: {}", size as u32 * 8, format_tokens(tokens)))
}

/// Checks the address and the immediate of an instruction against the size they are encoded with.
fn operand_range_error(m: &str, ops: &[ParsedOperand]) -> Option<String> {
    for op in ops {
        if let ParsedOperand::Mem(mem) = op {
            // LEA wraps the address around, as the original does.
            if m != "LEA" {
                let e = range_error(mem.disp_value, 2, &mem.disp_expr_tokens);
                if e.is_some() {
                    return e;
                }
            }
        }
    }
    let byte = match m {
        "IN" | "OUT" => true,
        _ if shift_group_op(m).is_some() => true,
        _ => match ops.first() {
            Some(ParsedOperand::Reg8 { .. }) => true,
            Some(ParsedOperand::Mem(mem)) => mem.size == Some(1),
            _ => false,
        },
    };
    ops.iter().find_map(|op| match op {
        ParsedOperand::Imm { value, is_relocatable_seg: false, tokens, .. } if m != "LEA" => {
            range_error(*value, if byte { 1 } else { 2 }, tokens)
        }
        _ => None,
    })
}

pub fn encode_instruction(
    mnemonic_raw: &str,
    operand_groups: &[Vec<Token>],
    ctx: &ExprContext,
    opts: &EncodeOptions,
) -> EncodeOutput {
    let m_owned = mnemonic_raw.to_ascii_uppercase();
    let m = m_owned.as_str();

    // Zero-operand instructions
    if operand_groups.is_empty() {
        if m == "RET" && opts.in_far_proc {
            return EncodeOutput::ok(vec![0xcb]);
        }
        if let Some(b) = zero_op_bytes(m) {
            return EncodeOutput::ok(b.to_vec());
        }
    }

    // AAM / AAD with optional imm8
    if m == "AAM" || m == "AAD" {
        let base = if m == "AAM" { 0xd4 } else { 0xd5 };
        if operand_groups.is_empty() {
            return EncodeOutput::ok(vec![base, 0x0a]);
        }
        if operand_groups.len() == 1 {
            let r = evaluate_expression(&operand_groups[0], ctx);
            if !opts.is_pass1 && !r.resolved {
                return EncodeOutput::err(format!(
                    "undeclared identifier: {}",
                    format_tokens(&operand_groups[0])
                ));
            }
            if let Some(e) = range_error(r.value, 1, &operand_groups[0]).filter(|_| !opts.is_pass1) {
                return EncodeOutput::err(e);
            }
            return EncodeOutput::ok(vec![base, lo(r.value)]);
        }
        return EncodeOutput::err(format!("{} takes at most 1 operand", m));
    }

    // RET / RETN / RETF with optional pop count
    if m == "RET" || m == "RETN" || m == "RETF" {
        if operand_groups.len() != 1 {
            return EncodeOutput::err(format!("{} takes 0 or 1 operand", m));
        }
        let r = evaluate_expression(&operand_groups[0], ctx);
        if !opts.is_pass1 && !r.resolved {
            return EncodeOutput::err(format!(
                "undeclared identifier: {}",
                format_tokens(&operand_groups[0])
            ));
        }
        if let Some(e) = range_error(r.value, 2, &operand_groups[0]).filter(|_| !opts.is_pass1) {
            return EncodeOutput::err(e);
        }
        let op = if m == "RETF" || (m == "RET" && opts.in_far_proc) {
            0xca
        } else {
            0xc2
        };
        return EncodeOutput::ok(vec![op, lo(r.value), hi(r.value)]);
    }

    // INT n
    if m == "INT" {
        if operand_groups.len() != 1 {
            return EncodeOutput::err("INT requires 1 operand");
        }
        let r = evaluate_expression(&operand_groups[0], ctx);
        if !opts.is_pass1 && !r.resolved {
            return EncodeOutput::err(format!(
                "undeclared identifier: {}",
                format_tokens(&operand_groups[0])
            ));
        }
        if let Some(e) = range_error(r.value, 1, &operand_groups[0]).filter(|_| !opts.is_pass1) {
            return EncodeOutput::err(e);
        }
        let n = lo(r.value);
        if n == 3 {
            return EncodeOutput::ok(vec![0xcc]);
        }
        return EncodeOutput::ok(vec![0xcd, n]);
    }

    // ENTER imm16, imm8
    if m == "ENTER" {
        if operand_groups.len() != 2 {
            return EncodeOutput::err("ENTER requires 2 operands");
        }
        let s = evaluate_expression(&operand_groups[0], ctx);
        let l = evaluate_expression(&operand_groups[1], ctx);
        if !opts.is_pass1 && !s.resolved {
            return EncodeOutput::err(format!(
                "undeclared identifier: {}",
                format_tokens(&operand_groups[0])
            ));
        }
        if !opts.is_pass1 && !l.resolved {
            return EncodeOutput::err(format!(
                "undeclared identifier: {}",
                format_tokens(&operand_groups[1])
            ));
        }
        let range = range_error(s.value, 2, &operand_groups[0]).or(range_error(l.value, 1, &operand_groups[1]));
        if let Some(e) = range.filter(|_| !opts.is_pass1) {
            return EncodeOutput::err(e);
        }
        return EncodeOutput::ok(vec![0xc8, lo(s.value), hi(s.value), lo(l.value)]);
    }

    // Conditional jumps (Jcc)
    if let Some(opcode) = jcc_opcode(m) {
        if operand_groups.len() != 1 {
            return EncodeOutput::err(format!("{} requires 1 operand", m));
        }
        let mut target_toks = operand_groups[0].as_slice();
        if target_toks.len() >= 2
            && target_toks[0].kind == TokenKind::Ident
            && (target_toks[0].upper == "SHORT" || target_toks[0].upper == "NEAR")
        {
            target_toks = if target_toks.get(1).is_some_and(|t| t.upper == "PTR") {
                &target_toks[2..]
            } else {
                &target_toks[1..]
            };
        }
        let target = evaluate_expression(target_toks, ctx);
        if !opts.is_pass1 && !target.resolved {
            return EncodeOutput::err(format!("cannot find label: {}", format_tokens(target_toks)));
        }

        if opts.is_pass1 && !target.resolved && !opts.force_wide_jump {
            return EncodeOutput::ok(vec![opcode, 0x00]);
        }

        let rel_short = target.value - (opts.current_offset as i64 + 2);
        if !opts.force_wide_jump && target.resolved && (-128..=127).contains(&rel_short) {
            return EncodeOutput::ok(vec![opcode, lo(rel_short)]);
        }

        // Rule 5: Auto-widen Jcc -> J!cc +3 ; JMP rel16 (5 bytes)
        let inv_opcode = opcode ^ 0x01;
        let rel_near = target.value - (opts.current_offset as i64 + 5);
        return EncodeOutput::ok(vec![inv_opcode, 0x03, 0xe9, lo(rel_near), hi(rel_near)]);
    }

    // LOOP / LOOPE / LOOPZ / LOOPNE / LOOPNZ / JCXZ
    if matches!(m, "LOOP" | "LOOPE" | "LOOPZ" | "LOOPNE" | "LOOPNZ" | "JCXZ") {
        if operand_groups.len() != 1 {
            return EncodeOutput::err(format!("{} requires 1 operand", m));
        }
        let opcode: u8 = match m {
            "LOOPNE" | "LOOPNZ" => 0xe0,
            "LOOPE" | "LOOPZ" => 0xe1,
            "LOOP" => 0xe2,
            "JCXZ" => 0xe3,
            _ => unreachable!(),
        };
        let target = evaluate_expression(&operand_groups[0], ctx);
        if !opts.is_pass1 && !target.resolved {
            return EncodeOutput::err(format!(
                "cannot find label: {}",
                format_tokens(&operand_groups[0])
            ));
        }
        if opts.is_pass1 && !target.resolved && !opts.force_wide_jump {
            return EncodeOutput::ok(vec![opcode, 0x00]);
        }
        let rel = target.value - (opts.current_offset as i64 + 2);
        if opts.force_wide_jump || (target.resolved && !(-128..=127).contains(&rel)) {
            // Out of short range: same expansions as emu8086.exe v4.08 (<guard> +3 ; JMP rel16)
            let mut bytes: Vec<u8> = match m {
                "LOOP" => vec![0x49, 0xe3, 0x03],       // DEC CX ; JCXZ +3
                "JCXZ" => vec![0x0b, 0xc9, 0x75, 0x03], // OR CX, CX ; JNE +3
                _ => vec![opcode ^ 0x01, 0x03],         // LOOPE <-> LOOPNE +3
            };
            let rel_near = target.value - (opts.current_offset as i64 + bytes.len() as i64 + 3);
            bytes.extend([0xe9, lo(rel_near), hi(rel_near)]);
            return EncodeOutput::ok(bytes);
        }
        return EncodeOutput::ok(vec![opcode, lo(rel)]);
    }

    // JMP
    if m == "JMP" {
        if operand_groups.len() != 1 {
            return EncodeOutput::err("JMP requires 1 operand");
        }
        let mut force_short = false;
        let mut force_near = false;
        let mut force_far = false;
        let mut stripped = operand_groups[0].as_slice();
        if !stripped.is_empty() && stripped[0].kind == TokenKind::Ident {
            match stripped[0].upper.as_str() {
                "SHORT" => {
                    force_short = true;
                    stripped = if stripped.get(1).is_some_and(|t| t.upper == "PTR") {
                        &stripped[2..]
                    } else {
                        &stripped[1..]
                    };
                }
                "NEAR" => {
                    force_near = true;
                    stripped = if stripped.get(1).is_some_and(|t| t.upper == "PTR") {
                        &stripped[2..]
                    } else {
                        &stripped[1..]
                    };
                }
                "FAR" => {
                    force_far = true;
                    stripped = if stripped.get(1).is_some_and(|t| t.upper == "PTR") {
                        &stripped[2..]
                    } else {
                        &stripped[1..]
                    };
                }
                _ => {}
            }
        }

        let op = match parse_operand(stripped, ctx) {
            Ok(o) => o,
            Err(e) => return EncodeOutput::err(e),
        };
        if let Err(e) = check_operand_resolved(&op, stripped, opts.is_pass1, true) {
            return EncodeOutput::err(e);
        }

        return match op {
            ParsedOperand::FarPtr {
                seg_value,
                off_value,
                ..
            } => EncodeOutput::ok(vec![
                0xea,
                (off_value & 0xff) as u8,
                (off_value >> 8) as u8,
                (seg_value & 0xff) as u8,
                (seg_value >> 8) as u8,
            ]),
            ParsedOperand::Reg16 { reg, .. } => EncodeOutput::ok(vec![0xff, mod_rm_byte(3, 4, reg)]),
            ParsedOperand::Mem(mem) => {
                let sub_op = if force_far || mem.size == Some(4) { 5 } else { 4 };
                let (modrm, disp) = encode_mem_modrm(sub_op, &mem, opts.is_pass1);
                let mut body = vec![0xff, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(&mem), body, Vec::new())
            }
            ParsedOperand::Imm {
                value, resolved, ..
            } => {
                if opts.is_pass1 && !resolved && !force_short {
                    return EncodeOutput::ok(vec![0xe9, 0x00, 0x00]);
                }
                let rel_short = value - (opts.current_offset as i64 + 2);
                if force_short {
                    if resolved && !(-128..=127).contains(&rel_short) {
                        return EncodeOutput::err(format!("JMP SHORT out of range ({})", rel_short));
                    }
                    return EncodeOutput::ok(vec![0xeb, lo(rel_short)]);
                }
                if !force_near
                    && !opts.force_wide_jump
                    && resolved
                    && (-128..=127).contains(&rel_short)
                {
                    return EncodeOutput::ok(vec![0xeb, lo(rel_short)]);
                }
                let rel_near = value - (opts.current_offset as i64 + 3);
                EncodeOutput::ok(vec![0xe9, lo(rel_near), hi(rel_near)])
            }
            _ => EncodeOutput::err("Invalid JMP operand"),
        };
    }

    // CALL
    if m == "CALL" {
        if operand_groups.len() != 1 {
            return EncodeOutput::err("CALL requires 1 operand");
        }
        let mut force_far = false;
        let mut stripped = operand_groups[0].as_slice();
        if !stripped.is_empty() && stripped[0].kind == TokenKind::Ident {
            match stripped[0].upper.as_str() {
                "NEAR" => {
                    stripped = if stripped.get(1).is_some_and(|t| t.upper == "PTR") {
                        &stripped[2..]
                    } else {
                        &stripped[1..]
                    };
                }
                "FAR" => {
                    force_far = true;
                    stripped = if stripped.get(1).is_some_and(|t| t.upper == "PTR") {
                        &stripped[2..]
                    } else {
                        &stripped[1..]
                    };
                }
                _ => {}
            }
        }
        let op = match parse_operand(stripped, ctx) {
            Ok(o) => o,
            Err(e) => return EncodeOutput::err(e),
        };
        if let Err(e) = check_operand_resolved(&op, stripped, opts.is_pass1, true) {
            return EncodeOutput::err(e);
        }

        return match op {
            ParsedOperand::FarPtr {
                seg_value,
                off_value,
                ..
            } => EncodeOutput::ok(vec![
                0x9a,
                (off_value & 0xff) as u8,
                (off_value >> 8) as u8,
                (seg_value & 0xff) as u8,
                (seg_value >> 8) as u8,
            ]),
            ParsedOperand::Reg16 { reg, .. } => EncodeOutput::ok(vec![0xff, mod_rm_byte(3, 2, reg)]),
            ParsedOperand::Mem(mem) => {
                let sub_op = if force_far || mem.size == Some(4) { 3 } else { 2 };
                let (modrm, disp) = encode_mem_modrm(sub_op, &mem, opts.is_pass1);
                let mut body = vec![0xff, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(&mem), body, Vec::new())
            }
            ParsedOperand::Imm { value, .. } => {
                let rel = value - (opts.current_offset as i64 + 3);
                EncodeOutput::ok(vec![0xe8, lo(rel), hi(rel)])
            }
            _ => EncodeOutput::err("Invalid CALL operand"),
        };
    }

    if let Some(fpu_out) = encode_fpu_instruction(m, operand_groups, ctx, opts) {
        return fpu_out;
    }

    // Parse remaining operands
    let mut ops = Vec::with_capacity(operand_groups.len());
    for grp in operand_groups {
        match parse_operand(grp, ctx) {
            Ok(p) => {
                if let Err(e) = check_operand_resolved(&p, grp, opts.is_pass1, false) {
                    return EncodeOutput::err(e);
                }
                ops.push(p);
            }
            Err(e) => return EncodeOutput::err(e),
        }
    }
    if !opts.is_pass1 {
        if let Some(e) = operand_range_error(m, &ops) {
            return EncodeOutput::err(e);
        }
    }

    // PUSH
    if m == "PUSH" {
        if ops.len() != 1 {
            return EncodeOutput::err("PUSH requires 1 operand");
        }
        return match &ops[0] {
            ParsedOperand::Reg16 { reg, .. } => EncodeOutput::ok(vec![0x50 + reg]),
            ParsedOperand::SegReg { reg, .. } => EncodeOutput::ok(vec![0x06 | (reg << 3)]),
            ParsedOperand::Mem(mem) => {
                if mem.size == Some(1) {
                    return EncodeOutput::err("Cannot PUSH byte operand");
                }
                let (modrm, disp) = encode_mem_modrm(6, mem, opts.is_pass1);
                let mut body = vec![0xff, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            ParsedOperand::Imm {
                value,
                resolved,
                is_relocatable_seg,
                ..
            } => {
                if *is_relocatable_seg {
                    return EncodeOutput::ok_reloc(vec![0x68, lo(*value), hi(*value)], vec![1]);
                }
                if opts.is_pass1 && !*resolved {
                    return EncodeOutput::ok(vec![0x68, 0, 0]);
                }
                if fits_signed8(*value) {
                    return EncodeOutput::ok(vec![0x6a, lo(*value)]);
                }
                EncodeOutput::ok(vec![0x68, lo(*value), hi(*value)])
            }
            _ => EncodeOutput::err("Invalid PUSH operand"),
        };
    }

    // POP
    if m == "POP" {
        if ops.len() != 1 {
            return EncodeOutput::err("POP requires 1 operand");
        }
        return match &ops[0] {
            ParsedOperand::Reg16 { reg, .. } => EncodeOutput::ok(vec![0x58 + reg]),
            ParsedOperand::SegReg { reg, .. } => {
                if *reg == 1 {
                    return EncodeOutput::err("Cannot POP CS");
                }
                EncodeOutput::ok(vec![0x07 | (reg << 3)])
            }
            ParsedOperand::Mem(mem) => {
                if mem.size == Some(1) {
                    return EncodeOutput::err("Cannot POP byte operand");
                }
                let (modrm, disp) = encode_mem_modrm(0, mem, opts.is_pass1);
                let mut body = vec![0x8f, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            _ => EncodeOutput::err("Invalid POP operand"),
        };
    }

    // INC / DEC
    if m == "INC" || m == "DEC" {
        if ops.len() != 1 {
            return EncodeOutput::err(format!("{} requires 1 operand", m));
        }
        let is_dec = m == "DEC";
        let sub: u8 = if is_dec { 1 } else { 0 };
        return match &ops[0] {
            ParsedOperand::Reg16 { reg, .. } => {
                EncodeOutput::ok(vec![(if is_dec { 0x48 } else { 0x40 }) + reg])
            }
            ParsedOperand::Reg8 { reg, .. } => {
                EncodeOutput::ok(vec![0xfe, mod_rm_byte(3, sub, *reg)])
            }
            ParsedOperand::Mem(mem) => {
                let sz = mem.size.unwrap_or(1);
                if sz != 1 && sz != 2 {
                    return EncodeOutput::err(format!("Invalid size for {}", m));
                }
                let (modrm, disp) = encode_mem_modrm(sub, mem, opts.is_pass1);
                let mut body = vec![if sz == 1 { 0xfe } else { 0xff }, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            _ => EncodeOutput::err(format!("Invalid {} operand", m)),
        };
    }

    // Unary F6 / F7: NOT(2), NEG(3), MUL(4), IMUL(5), DIV(6), IDIV(7)
    let f6_f7_sub = match m {
        "NOT" => Some(2u8),
        "NEG" => Some(3u8),
        "MUL" => Some(4u8),
        "IMUL" => Some(5u8),
        "DIV" => Some(6u8),
        "IDIV" => Some(7u8),
        _ => None,
    };
    if let Some(sub) = f6_f7_sub {
        if ops.len() == 1 {
            return match &ops[0] {
                ParsedOperand::Reg8 { reg, .. } => {
                    EncodeOutput::ok(vec![0xf6, mod_rm_byte(3, sub, *reg)])
                }
                ParsedOperand::Reg16 { reg, .. } => {
                    EncodeOutput::ok(vec![0xf7, mod_rm_byte(3, sub, *reg)])
                }
                ParsedOperand::Mem(mem) => {
                    let sz = mem.size.unwrap_or(1);
                    let (modrm, disp) = encode_mem_modrm(sub, mem, opts.is_pass1);
                    let mut body = vec![if sz == 1 { 0xf6 } else { 0xf7 }, modrm];
                    body.extend(disp);
                    emit_with_seg_prefix(Some(mem), body, Vec::new())
                }
                _ => EncodeOutput::err(format!("Invalid {} operand", m)),
            };
        }
    }

    // 80186 2-op / 3-op IMUL: IMUL reg16, imm  OR  IMUL reg16, rm16, imm
    if m == "IMUL" && (ops.len() == 2 || ops.len() == 3) {
        let dest_reg = match &ops[0] {
            ParsedOperand::Reg16 { reg, .. } => *reg,
            _ => {
                return EncodeOutput::err(
                    "Multi-operand IMUL requires 16-bit register destination",
                )
            }
        };
        let src = if ops.len() == 2 { &ops[0] } else { &ops[1] };
        let imm = if ops.len() == 2 { &ops[1] } else { &ops[2] };
        let (imm_val, imm_resolved, imm_reloc) = match imm {
            ParsedOperand::Imm {
                value,
                resolved,
                is_relocatable_seg,
                ..
            } => (*value, *resolved, *is_relocatable_seg),
            _ => return EncodeOutput::err("Multi-operand IMUL requires immediate multiplier"),
        };
        let is_short = !imm_reloc && imm_resolved && fits_signed8(imm_val);
        let opcode: u8 = if is_short { 0x6b } else { 0x69 };
        let imm_bytes = if is_short {
            vec![lo(imm_val)]
        } else {
            vec![lo(imm_val), hi(imm_val)]
        };
        return match src {
            ParsedOperand::Reg16 { reg, .. } => {
                let mut body = vec![opcode, mod_rm_byte(3, dest_reg, *reg)];
                body.extend(imm_bytes);
                EncodeOutput::ok(body)
            }
            ParsedOperand::Mem(mem) => {
                let (modrm, disp) = encode_mem_modrm(dest_reg, mem, opts.is_pass1);
                let mut body = vec![opcode, modrm];
                body.extend(disp);
                body.extend(imm_bytes);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            _ => EncodeOutput::err("Invalid IMUL operands"),
        };
    }

    // BOUND reg16, mem32 (80186)
    if m == "BOUND" {
        if ops.len() != 2 {
            return EncodeOutput::err("BOUND requires reg16, mem");
        }
        return match (&ops[0], &ops[1]) {
            (ParsedOperand::Reg16 { reg, .. }, ParsedOperand::Mem(mem)) => {
                let (modrm, disp) = encode_mem_modrm(*reg, mem, opts.is_pass1);
                let mut body = vec![0x62, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            _ => EncodeOutput::err("BOUND requires reg16, mem"),
        };
    }

    // IN
    if m == "IN" {
        if ops.len() != 2 {
            return EncodeOutput::err("IN requires 2 operands");
        }
        let w: u8 = match &ops[0] {
            ParsedOperand::Reg8 { reg: 0, .. } => 0,
            ParsedOperand::Reg16 { reg: 0, .. } => 1,
            _ => return EncodeOutput::err("IN destination must be AL or AX"),
        };
        return match &ops[1] {
            ParsedOperand::Reg16 { reg: 2, .. } => EncodeOutput::ok(vec![0xec | w]),
            ParsedOperand::Imm { value, .. } => EncodeOutput::ok(vec![0xe4 | w, lo(*value)]),
            _ => EncodeOutput::err("IN port must be DX or imm8"),
        };
    }

    // OUT
    if m == "OUT" {
        if ops.len() != 2 {
            return EncodeOutput::err("OUT requires 2 operands");
        }
        let w: u8 = match &ops[1] {
            ParsedOperand::Reg8 { reg: 0, .. } => 0,
            ParsedOperand::Reg16 { reg: 0, .. } => 1,
            _ => return EncodeOutput::err("OUT source must be AL or AX"),
        };
        return match &ops[0] {
            ParsedOperand::Reg16 { reg: 2, .. } => EncodeOutput::ok(vec![0xee | w]),
            ParsedOperand::Imm { value, .. } => EncodeOutput::ok(vec![0xe6 | w, lo(*value)]),
            _ => EncodeOutput::err("OUT port must be DX or imm8"),
        };
    }

    // LEA reg16, mem
    if m == "LEA" {
        if ops.len() != 2 {
            return EncodeOutput::err("LEA requires reg16, mem");
        }
        let dest_reg = match &ops[0] {
            ParsedOperand::Reg16 { reg, .. } => *reg,
            _ => return EncodeOutput::err("LEA requires reg16, mem"),
        };
        return match &ops[1] {
            ParsedOperand::Mem(mem) => {
                // Rule 5: LEA reg16, bare_var (no index/base reg) -> MOV reg16, offset var (B8+r lo hi)!
                if mem.is_direct_only && mem.seg_override.is_none() {
                    return EncodeOutput::ok(vec![
                        0xb8 + dest_reg,
                        lo(mem.disp_value),
                        hi(mem.disp_value),
                    ]);
                }
                let (modrm, disp) = encode_mem_modrm(dest_reg, mem, opts.is_pass1);
                let mut body = vec![0x8d, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            ParsedOperand::Imm { value, .. } => {
                EncodeOutput::ok(vec![0xb8 + dest_reg, lo(*value), hi(*value)])
            }
            _ => EncodeOutput::err("Invalid LEA source"),
        };
    }

    // LDS / LES
    if m == "LDS" || m == "LES" {
        if ops.len() != 2 {
            return EncodeOutput::err(format!("{} requires reg16, mem", m));
        }
        return match (&ops[0], &ops[1]) {
            (ParsedOperand::Reg16 { reg, .. }, ParsedOperand::Mem(mem)) => {
                let opcode: u8 = if m == "LDS" { 0xc5 } else { 0xc4 };
                let (modrm, disp) = encode_mem_modrm(*reg, mem, opts.is_pass1);
                let mut body = vec![opcode, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            _ => EncodeOutput::err(format!("{} requires reg16, mem", m)),
        };
    }

    // Shifts and rotates
    if let Some(sub) = shift_group_op(m) {
        if ops.len() != 2 {
            return EncodeOutput::err(format!("{} requires 2 operands", m));
        }
        let size: u8 = match &ops[0] {
            ParsedOperand::Reg8 { .. } => 1,
            ParsedOperand::Reg16 { .. } => 2,
            ParsedOperand::Mem(mem) => {
                if mem.size == Some(2) {
                    2
                } else {
                    1
                }
            }
            _ => return EncodeOutput::err(format!("Invalid target for {}", m)),
        };
        let w: u8 = if size == 2 { 1 } else { 0 };

        if let ParsedOperand::Reg8 { reg: 1, .. } = &ops[1] {
            // CL
            return match &ops[0] {
                ParsedOperand::Reg8 { reg, .. } | ParsedOperand::Reg16 { reg, .. } => {
                    EncodeOutput::ok(vec![0xd2 | w, mod_rm_byte(3, sub, *reg)])
                }
                ParsedOperand::Mem(mem) => {
                    let (modrm, disp) = encode_mem_modrm(sub, mem, opts.is_pass1);
                    let mut body = vec![0xd2 | w, modrm];
                    body.extend(disp);
                    emit_with_seg_prefix(Some(mem), body, Vec::new())
                }
                _ => unreachable!(),
            };
        }

        if let ParsedOperand::Imm {
            value, resolved, ..
        } = &ops[1]
        {
            // Rule 5: Unroll multi-bit immediate shifts/rotates into sequential 1-bit D0/D1 opcodes!
            let cnt: usize = if *resolved { (value & 0xff) as usize } else { 1 };
            if cnt == 0 {
                return EncodeOutput::ok(Vec::new());
            }
            let single = match &ops[0] {
                ParsedOperand::Reg8 { reg, .. } | ParsedOperand::Reg16 { reg, .. } => {
                    EncodeOutput::ok(vec![0xd0 | w, mod_rm_byte(3, sub, *reg)])
                }
                ParsedOperand::Mem(mem) => {
                    let (modrm, disp) = encode_mem_modrm(sub, mem, opts.is_pass1);
                    let mut body = vec![0xd0 | w, modrm];
                    body.extend(disp);
                    emit_with_seg_prefix(Some(mem), body, Vec::new())
                }
                _ => unreachable!(),
            };
            let mut repeated = Vec::with_capacity(single.bytes.len() * cnt);
            for _ in 0..cnt {
                repeated.extend_from_slice(&single.bytes);
            }
            return EncodeOutput::ok(repeated);
        }

        return EncodeOutput::err(format!("{} count must be 1, immediate, or CL", m));
    }

    // XCHG
    if m == "XCHG" {
        if ops.len() != 2 {
            return EncodeOutput::err("XCHG requires 2 operands");
        }
        return match (&ops[0], &ops[1]) {
            (ParsedOperand::Reg16 { reg: a, .. }, ParsedOperand::Reg16 { reg: b, .. }) => {
                if *a == 0 {
                    EncodeOutput::ok(vec![0x90 + *b])
                } else if *b == 0 {
                    EncodeOutput::ok(vec![0x90 + *a])
                } else {
                    EncodeOutput::ok(vec![0x87, mod_rm_byte(3, *a, *b)])
                }
            }
            (ParsedOperand::Reg8 { reg: a, .. }, ParsedOperand::Reg8 { reg: b, .. }) => {
                EncodeOutput::ok(vec![0x86, mod_rm_byte(3, *a, *b)])
            }
            (ParsedOperand::Reg8 { reg, .. }, ParsedOperand::Mem(mem)) => {
                if mem.size.is_some_and(|s| s != 1) {
                    return EncodeOutput::err("Operand size mismatch in XCHG");
                }
                let (modrm, disp) = encode_mem_modrm(*reg, mem, opts.is_pass1);
                let mut body = vec![0x86, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            (ParsedOperand::Reg16 { reg, .. }, ParsedOperand::Mem(mem)) => {
                if mem.size.is_some_and(|s| s != 2) {
                    return EncodeOutput::err("Operand size mismatch in XCHG");
                }
                let (modrm, disp) = encode_mem_modrm(*reg, mem, opts.is_pass1);
                let mut body = vec![0x87, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            (ParsedOperand::Mem(mem), ParsedOperand::Reg8 { reg, .. }) => {
                if mem.size.is_some_and(|s| s != 1) {
                    return EncodeOutput::err("Operand size mismatch in XCHG");
                }
                let (modrm, disp) = encode_mem_modrm(*reg, mem, opts.is_pass1);
                let mut body = vec![0x86, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            (ParsedOperand::Mem(mem), ParsedOperand::Reg16 { reg, .. }) => {
                if mem.size.is_some_and(|s| s != 2) {
                    return EncodeOutput::err("Operand size mismatch in XCHG");
                }
                let (modrm, disp) = encode_mem_modrm(*reg, mem, opts.is_pass1);
                let mut body = vec![0x87, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            _ => EncodeOutput::err("Invalid XCHG operands"),
        };
    }

    // TEST
    if m == "TEST" {
        if ops.len() != 2 {
            return EncodeOutput::err("TEST requires 2 operands");
        }
        return match (&ops[0], &ops[1]) {
            (ParsedOperand::Reg8 { reg: a, .. }, ParsedOperand::Reg8 { reg: b, .. }) => {
                EncodeOutput::ok(vec![0x84, mod_rm_byte(3, *a, *b)])
            }
            (ParsedOperand::Reg16 { reg: a, .. }, ParsedOperand::Reg16 { reg: b, .. }) => {
                EncodeOutput::ok(vec![0x85, mod_rm_byte(3, *a, *b)])
            }
            (ParsedOperand::Reg8 { reg, .. }, ParsedOperand::Mem(mem)) => {
                let (modrm, disp) = encode_mem_modrm(*reg, mem, opts.is_pass1);
                let mut body = vec![0x84, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            (ParsedOperand::Reg16 { reg, .. }, ParsedOperand::Mem(mem)) => {
                let (modrm, disp) = encode_mem_modrm(*reg, mem, opts.is_pass1);
                let mut body = vec![0x85, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            (ParsedOperand::Mem(mem), ParsedOperand::Reg8 { reg, .. }) => {
                let (modrm, disp) = encode_mem_modrm(*reg, mem, opts.is_pass1);
                let mut body = vec![0x84, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            (ParsedOperand::Mem(mem), ParsedOperand::Reg16 { reg, .. }) => {
                let (modrm, disp) = encode_mem_modrm(*reg, mem, opts.is_pass1);
                let mut body = vec![0x85, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(mem), body, Vec::new())
            }
            (ParsedOperand::Reg8 { reg, .. }, ParsedOperand::Imm { value, .. }) => {
                if *reg == 0 {
                    EncodeOutput::ok(vec![0xa8, lo(*value)])
                } else {
                    EncodeOutput::ok(vec![0xf6, mod_rm_byte(3, 0, *reg), lo(*value)])
                }
            }
            (ParsedOperand::Reg16 { reg, .. }, ParsedOperand::Imm { value, .. }) => {
                if *reg == 0 {
                    EncodeOutput::ok(vec![0xa9, lo(*value), hi(*value)])
                } else {
                    EncodeOutput::ok(vec![0xf7, mod_rm_byte(3, 0, *reg), lo(*value), hi(*value)])
                }
            }
            (ParsedOperand::Mem(mem), ParsedOperand::Imm { value, .. }) => {
                let sz = mem.size.unwrap_or(if (-128..=255).contains(value) { 1 } else { 2 });
                let (modrm, disp) = encode_mem_modrm(0, mem, opts.is_pass1);
                if sz == 1 {
                    let mut body = vec![0xf6, modrm];
                    body.extend(disp);
                    body.push(lo(*value));
                    emit_with_seg_prefix(Some(mem), body, Vec::new())
                } else {
                    let mut body = vec![0xf7, modrm];
                    body.extend(disp);
                    body.push(lo(*value));
                    body.push(hi(*value));
                    emit_with_seg_prefix(Some(mem), body, Vec::new())
                }
            }
            _ => EncodeOutput::err("Invalid TEST operands"),
        };
    }

    // ALU 2-operand: ADD, OR, ADC, SBB, AND, SUB, XOR, CMP
    if let Some(alu_op) = alu_group_op(m) {
        if ops.len() != 2 {
            return EncodeOutput::err(format!("{} requires 2 operands", m));
        }
        let base_op = alu_op << 3;
        return match (&ops[0], &ops[1]) {
            // Reg, Reg -> d=1 (Rule 1: reg=dest, rm=src)
            (ParsedOperand::Reg8 { reg: d, .. }, ParsedOperand::Reg8 { reg: s, .. }) => {
                EncodeOutput::ok(vec![base_op | 0x02, mod_rm_byte(3, *d, *s)])
            }
            (ParsedOperand::Reg16 { reg: d, .. }, ParsedOperand::Reg16 { reg: s, .. }) => {
                EncodeOutput::ok(vec![base_op | 0x03, mod_rm_byte(3, *d, *s)])
            }
            // Reg, Mem -> d=1
            (ParsedOperand::Reg8 { reg: d, .. }, ParsedOperand::Mem(src)) => {
                if src.size.is_some_and(|s| s != 1) {
                    return EncodeOutput::err(format!("Operand size mismatch in {}", m));
                }
                let (modrm, disp) = encode_mem_modrm(*d, src, opts.is_pass1);
                let mut body = vec![base_op | 0x02, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(src), body, Vec::new())
            }
            (ParsedOperand::Reg16 { reg: d, .. }, ParsedOperand::Mem(src)) => {
                if src.size.is_some_and(|s| s != 2) {
                    return EncodeOutput::err(format!("Operand size mismatch in {}", m));
                }
                let (modrm, disp) = encode_mem_modrm(*d, src, opts.is_pass1);
                let mut body = vec![base_op | 0x03, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(src), body, Vec::new())
            }
            // Mem, Reg -> d=0
            (ParsedOperand::Mem(dest), ParsedOperand::Reg8 { reg: s, .. }) => {
                if dest.size.is_some_and(|sz| sz != 1) {
                    return EncodeOutput::err(format!("Operand size mismatch in {}", m));
                }
                let (modrm, disp) = encode_mem_modrm(*s, dest, opts.is_pass1);
                let mut body = vec![base_op, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(dest), body, Vec::new())
            }
            (ParsedOperand::Mem(dest), ParsedOperand::Reg16 { reg: s, .. }) => {
                if dest.size.is_some_and(|sz| sz != 2) {
                    return EncodeOutput::err(format!("Operand size mismatch in {}", m));
                }
                let (modrm, disp) = encode_mem_modrm(*s, dest, opts.is_pass1);
                let mut body = vec![base_op | 0x01, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(dest), body, Vec::new())
            }
            // AL/reg8, imm8
            (ParsedOperand::Reg8 { reg: d, .. }, ParsedOperand::Imm { value, .. }) => {
                if *d == 0 {
                    EncodeOutput::ok(vec![base_op | 0x04, lo(*value)])
                } else {
                    EncodeOutput::ok(vec![0x80, mod_rm_byte(3, alu_op, *d), lo(*value)])
                }
            }
            // AX/reg16, imm16
            (
                ParsedOperand::Reg16 { reg: d, .. },
                ParsedOperand::Imm {
                    value,
                    resolved,
                    is_relocatable_seg,
                    ..
                },
            ) => {
                if *d == 0 {
                    return EncodeOutput::ok_reloc(
                        vec![base_op | 0x05, lo(*value), hi(*value)],
                        if *is_relocatable_seg { vec![1] } else { Vec::new() },
                    );
                }
                if !*is_relocatable_seg && *resolved && fits_signed8(*value) {
                    return EncodeOutput::ok(vec![0x83, mod_rm_byte(3, alu_op, *d), lo(*value)]);
                }
                EncodeOutput::ok_reloc(
                    vec![0x81, mod_rm_byte(3, alu_op, *d), lo(*value), hi(*value)],
                    if *is_relocatable_seg { vec![2] } else { Vec::new() },
                )
            }
            // Mem, imm
            (
                ParsedOperand::Mem(dest),
                ParsedOperand::Imm {
                    value,
                    resolved,
                    is_relocatable_seg,
                    ..
                },
            ) => {
                let sz: u8 = if dest.size == Some(2)
                    || *is_relocatable_seg
                    || *value > 255
                    || *value < -128
                {
                    2
                } else {
                    1
                };
                let (modrm, disp) = encode_mem_modrm(alu_op, dest, opts.is_pass1);
                if sz == 1 {
                    let mut body = vec![0x80, modrm];
                    body.extend(disp);
                    body.push(lo(*value));
                    return emit_with_seg_prefix(Some(dest), body, Vec::new());
                }
                if !*is_relocatable_seg && *resolved && fits_signed8(*value) {
                    let mut body = vec![0x83, modrm];
                    body.extend(disp);
                    body.push(lo(*value));
                    return emit_with_seg_prefix(Some(dest), body, Vec::new());
                }
                let header_len = 2 + disp.len();
                let mut body = vec![0x81, modrm];
                body.extend(disp);
                body.push(lo(*value));
                body.push(hi(*value));
                emit_with_seg_prefix(
                    Some(dest),
                    body,
                    if *is_relocatable_seg {
                        vec![header_len]
                    } else {
                        Vec::new()
                    },
                )
            }
            _ => EncodeOutput::err(format!("Invalid operands for {}", m)),
        };
    }

    // MOV
    if m == "MOV" {
        if ops.len() != 2 {
            return EncodeOutput::err("MOV requires 2 operands");
        }
        return match (&ops[0], &ops[1]) {
            // .COM has no relocations: emu8086.exe v4.08 emits MOV r/m16, CS for SEG x / @DATA
            (
                ParsedOperand::Reg16 { reg: d, .. },
                imm @ ParsedOperand::Imm { .. },
            ) if opts.is_com && is_segment_value(imm) => EncodeOutput::ok(vec![0x8c, mod_rm_byte(3, 1, *d)]),
            (
                ParsedOperand::Mem(dest),
                imm @ ParsedOperand::Imm { .. },
            ) if opts.is_com && is_segment_value(imm) && dest.sym_size != Some(1) => {
                let (modrm, disp) = encode_mem_modrm(1, dest, opts.is_pass1);
                let mut body = vec![0x8c, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(dest), body, Vec::new())
            }
            // Reg, Reg -> d=1 (Rule 1: 8A / 8B)
            (ParsedOperand::Reg8 { reg: d, .. }, ParsedOperand::Reg8 { reg: s, .. }) => {
                EncodeOutput::ok(vec![0x8a, mod_rm_byte(3, *d, *s)])
            }
            (ParsedOperand::Reg16 { reg: d, .. }, ParsedOperand::Reg16 { reg: s, .. }) => {
                EncodeOutput::ok(vec![0x8b, mod_rm_byte(3, *d, *s)])
            }
            // Short accumulator memory ops (Rule 2): AL/AX, [disp16] -> A0/A1
            (ParsedOperand::Reg8 { reg: 0, .. }, ParsedOperand::Mem(src)) if src.is_direct_only => {
                if src.size.is_some_and(|s| s != 1) && src.sym_size != Some(1) {
                    return EncodeOutput::err("Operand size mismatch in MOV");
                }
                emit_with_seg_prefix(
                    Some(src),
                    vec![0xa0, lo(src.disp_value), hi(src.disp_value)],
                    Vec::new(),
                )
            }
            (ParsedOperand::Reg16 { reg: 0, .. }, ParsedOperand::Mem(src))
                if src.is_direct_only && src.sym_size != Some(1) =>
            {
                if src.size.is_some_and(|s| s != 2 && s != 4) {
                    return EncodeOutput::err("Operand size mismatch in MOV");
                }
                emit_with_seg_prefix(
                    Some(src),
                    vec![0xa1, lo(src.disp_value), hi(src.disp_value)],
                    Vec::new(),
                )
            }
            (ParsedOperand::Mem(dest), ParsedOperand::Reg8 { reg: 0, .. })
                if dest.is_direct_only =>
            {
                if dest.size.is_some_and(|s| s != 1) && dest.sym_size != Some(1) {
                    return EncodeOutput::err("Operand size mismatch in MOV");
                }
                emit_with_seg_prefix(
                    Some(dest),
                    vec![0xa2, lo(dest.disp_value), hi(dest.disp_value)],
                    Vec::new(),
                )
            }
            (ParsedOperand::Mem(dest), ParsedOperand::Reg16 { reg: 0, .. })
                if dest.is_direct_only && dest.sym_size != Some(1) =>
            {
                if dest.size.is_some_and(|s| s != 2 && s != 4) {
                    return EncodeOutput::err("Operand size mismatch in MOV");
                }
                emit_with_seg_prefix(
                    Some(dest),
                    vec![0xa3, lo(dest.disp_value), hi(dest.disp_value)],
                    Vec::new(),
                )
            }
            // Reg, Mem -> 8A / 8B
            (ParsedOperand::Reg8 { reg: d, .. }, ParsedOperand::Mem(src)) => {
                if src.size.is_some_and(|s| s != 1) && src.sym_size != Some(1) {
                    return EncodeOutput::err("Operand size mismatch in MOV");
                }
                let (modrm, disp) = encode_mem_modrm(*d, src, opts.is_pass1);
                let mut body = vec![0x8a, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(src), body, Vec::new())
            }
            (ParsedOperand::Reg16 { reg: d, .. }, ParsedOperand::Mem(src)) => {
                if src.size.is_some_and(|s| s != 2 && s != 4) {
                    return EncodeOutput::err("Operand size mismatch in MOV");
                }
                let (modrm, disp) = encode_mem_modrm(*d, src, opts.is_pass1);
                let mut body = vec![0x8b, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(src), body, Vec::new())
            }
            // Mem, Reg -> 88 / 89
            (ParsedOperand::Mem(dest), ParsedOperand::Reg8 { reg: s, .. }) => {
                if dest.size.is_some_and(|sz| sz != 1) && dest.sym_size != Some(1) {
                    return EncodeOutput::err("Operand size mismatch in MOV");
                }
                let (modrm, disp) = encode_mem_modrm(*s, dest, opts.is_pass1);
                let mut body = vec![0x88, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(dest), body, Vec::new())
            }
            (ParsedOperand::Mem(dest), ParsedOperand::Reg16 { reg: s, .. }) => {
                if dest.size.is_some_and(|sz| sz != 2 && sz != 4) {
                    return EncodeOutput::err("Operand size mismatch in MOV");
                }
                let (modrm, disp) = encode_mem_modrm(*s, dest, opts.is_pass1);
                let mut body = vec![0x89, modrm];
                body.extend(disp);
                emit_with_seg_prefix(Some(dest), body, Vec::new())
            }
            // Reg, Imm -> B0+r / B8+r
            (ParsedOperand::Reg8 { reg: d, .. }, ParsedOperand::Imm { value, .. }) => {
                EncodeOutput::ok(vec![0xb0 + *d, lo(*value)])
            }
            (
                ParsedOperand::Reg16 { reg: d, .. },
                ParsedOperand::Imm {
                    value,
                    is_relocatable_seg,
                    ..
                },
            ) => EncodeOutput::ok_reloc(
                vec![0xb8 + *d, lo(*value), hi(*value)],
                if *is_relocatable_seg { vec![1] } else { Vec::new() },
            ),
            // Mem, Imm -> C6 /0 ib / C7 /0 iw
            (
                ParsedOperand::Mem(dest),
                ParsedOperand::Imm {
                    value,
                    is_relocatable_seg,
                    ..
                },
            ) => {
                let sz: u8 = if dest.size == Some(2)
                    || *is_relocatable_seg
                    || *value > 255
                    || *value < -128
                {
                    2
                } else {
                    1
                };
                let (modrm, disp) = encode_mem_modrm(0, dest, opts.is_pass1);
                if sz == 1 {
                    let mut body = vec![0xc6, modrm];
                    body.extend(disp);
                    body.push(lo(*value));
                    return emit_with_seg_prefix(Some(dest), body, Vec::new());
                }
                let header_len = 2 + disp.len();
                let mut body = vec![0xc7, modrm];
                body.extend(disp);
                body.push(lo(*value));
                body.push(hi(*value));
                emit_with_seg_prefix(
                    Some(dest),
                    body,
                    if *is_relocatable_seg {
                        vec![header_len]
                    } else {
                        Vec::new()
                    },
                )
            }
            // Segreg, rm16 -> 8E /r
            (ParsedOperand::SegReg { reg: d, .. }, src) => {
                if *d == 1 {
                    return EncodeOutput::err("Cannot MOV into CS");
                }
                match src {
                    ParsedOperand::Reg16 { reg: s, .. } => {
                        EncodeOutput::ok(vec![0x8e, mod_rm_byte(3, *d, *s)])
                    }
                    ParsedOperand::Mem(mem) => {
                        let (modrm, disp) = encode_mem_modrm(*d, mem, opts.is_pass1);
                        let mut body = vec![0x8e, modrm];
                        body.extend(disp);
                        emit_with_seg_prefix(Some(mem), body, Vec::new())
                    }
                    _ => EncodeOutput::err("Cannot load immediate directly into segment register"),
                }
            }
            // rm16, Segreg -> 8C /r
            (dest, ParsedOperand::SegReg { reg: s, .. }) => match dest {
                ParsedOperand::Reg16 { reg: d, .. } => {
                    EncodeOutput::ok(vec![0x8c, mod_rm_byte(3, *s, *d)])
                }
                ParsedOperand::Mem(mem) => {
                    let (modrm, disp) = encode_mem_modrm(*s, mem, opts.is_pass1);
                    let mut body = vec![0x8c, modrm];
                    body.extend(disp);
                    emit_with_seg_prefix(Some(mem), body, Vec::new())
                }
                _ => EncodeOutput::err("Invalid MOV operands"),
            },
            _ => EncodeOutput::err("Invalid MOV operands"),
        };
    }

    EncodeOutput::err(format!("Unknown or unsupported instruction '{}'", mnemonic_raw))
}

fn parse_fpu_st_reg(tokens: &[Token]) -> Option<u8> {
    if tokens.is_empty() {
        return None;
    }
    if tokens.len() == 1 && tokens[0].kind == TokenKind::Ident {
        let u = tokens[0].upper.as_str();
        if u == "ST" || u == "ST0" {
            return Some(0);
        }
        if let Some(rest) = u.strip_prefix("ST") {
            if rest.len() == 1 {
                if let Ok(n) = rest.parse::<u8>() {
                    if n <= 7 {
                        return Some(n);
                    }
                }
            }
        }
    }
    // ST ( n )
    if tokens.len() == 4
        && tokens[0].kind == TokenKind::Ident
        && tokens[0].upper == "ST"
        && tokens[1].kind == TokenKind::LParen
        && tokens[2].kind == TokenKind::Number
        && tokens[3].kind == TokenKind::RParen
    {
        if let Some(n) = tokens[2].num_value {
            if (0..=7).contains(&n) {
                return Some(n as u8);
            }
        }
    }
    None
}

fn encode_fpu_instruction(
    mn: &str,
    operand_groups: &[Vec<Token>],
    ctx: &ExprContext,
    opts: &EncodeOptions,
) -> Option<EncodeOutput> {
    // Zero-operand 8087 FPU instructions
    if operand_groups.is_empty() {
        let bytes: Option<&[u8]> = match mn {
            "FINIT" => Some(&[0x9b, 0xdb, 0xe3]),
            "FNINIT" => Some(&[0xdb, 0xe3]),
            "FCLEX" => Some(&[0x9b, 0xdb, 0xe2]),
            "FNCLEX" => Some(&[0xdb, 0xe2]),
            "FNOP" => Some(&[0xd9, 0xd0]),
            "FCHS" => Some(&[0xd9, 0xe0]),
            "FABS" => Some(&[0xd9, 0xe1]),
            "FTST" => Some(&[0xd9, 0xe4]),
            "FXAM" => Some(&[0xd9, 0xe5]),
            "FLD1" => Some(&[0xd9, 0xe8]),
            "FLDL2T" => Some(&[0xd9, 0xe9]),
            "FLDL2E" => Some(&[0xd9, 0xea]),
            "FLDPI" => Some(&[0xd9, 0xeb]),
            "FLDLG2" => Some(&[0xd9, 0xec]),
            "FLDLN2" => Some(&[0xd9, 0xed]),
            "FLDZ" => Some(&[0xd9, 0xee]),
            "F2XM1" => Some(&[0xd9, 0xf0]),
            "FYL2X" => Some(&[0xd9, 0xf1]),
            "FPTAN" => Some(&[0xd9, 0xf2]),
            "FPATAN" => Some(&[0xd9, 0xf3]),
            "FXTRACT" => Some(&[0xd9, 0xf4]),
            "FPREM1" => Some(&[0xd9, 0xf5]),
            "FDECSTP" => Some(&[0xd9, 0xf6]),
            "FINCSTP" => Some(&[0xd9, 0xf7]),
            "FPREM" => Some(&[0xd9, 0xf8]),
            "FYL2XP1" => Some(&[0xd9, 0xf9]),
            "FSQRT" => Some(&[0xd9, 0xfa]),
            "FSINCOS" => Some(&[0xd9, 0xfb]),
            "FRNDINT" => Some(&[0xd9, 0xfc]),
            "FSCALE" => Some(&[0xd9, 0xfd]),
            "FSIN" => Some(&[0xd9, 0xfe]),
            "FCOS" => Some(&[0xd9, 0xff]),
            "FADD" | "FADDP" => Some(&[0xde, 0xc1]),
            "FMUL" | "FMULP" => Some(&[0xde, 0xc9]),
            "FCOM" => Some(&[0xd8, 0xd1]),
            "FCOMP" => Some(&[0xd8, 0xd9]),
            "FCOMPP" => Some(&[0xde, 0xd9]),
            "FSUBR" | "FSUBRP" => Some(&[0xde, 0xe1]),
            "FSUB" | "FSUBP" => Some(&[0xde, 0xe9]),
            "FDIVR" | "FDIVRP" => Some(&[0xde, 0xf1]),
            "FDIV" | "FDIVP" => Some(&[0xde, 0xf9]),
            "FXCH" => Some(&[0xd9, 0xc9]),
            _ => None,
        };
        if let Some(b) = bytes {
            return Some(EncodeOutput::ok(b.to_vec()));
        }
    }

    // FSTSW AX / FNSTSW AX
    if (mn == "FSTSW" || mn == "FNSTSW") && operand_groups.len() == 1 {
        if operand_groups[0].len() == 1
            && operand_groups[0][0].kind == TokenKind::Ident
            && operand_groups[0][0].upper == "AX"
        {
            return Some(EncodeOutput::ok(if mn == "FSTSW" {
                vec![0x9b, 0xdf, 0xe0]
            } else {
                vec![0xdf, 0xe0]
            }));
        }
    }

    // Single-operand FPU instructions: ST(i) or memory
    if operand_groups.len() == 1 {
        if let Some(st_i) = parse_fpu_st_reg(&operand_groups[0]) {
            let enc: Option<[u8; 2]> = match mn {
                "FLD" => Some([0xd9, 0xc0 + st_i]),
                "FXCH" => Some([0xd9, 0xc8 + st_i]),
                "FST" => Some([0xdd, 0xd0 + st_i]),
                "FSTP" => Some([0xdd, 0xd8 + st_i]),
                "FFREE" => Some([0xdd, 0xc0 + st_i]),
                "FCOM" => Some([0xd8, 0xd0 + st_i]),
                "FCOMP" => Some([0xd8, 0xd8 + st_i]),
                "FUCOM" => Some([0xdd, 0xe0 + st_i]),
                "FUCOMP" => Some([0xdd, 0xe8 + st_i]),
                "FADD" => Some([0xd8, 0xc0 + st_i]),
                "FMUL" => Some([0xd8, 0xc8 + st_i]),
                "FSUB" => Some([0xd8, 0xe0 + st_i]),
                "FSUBR" => Some([0xd8, 0xe8 + st_i]),
                "FDIV" => Some([0xd8, 0xf0 + st_i]),
                "FDIVR" => Some([0xd8, 0xf8 + st_i]),
                "FADDP" => Some([0xde, 0xc0 + st_i]),
                "FMULP" => Some([0xde, 0xc8 + st_i]),
                "FSUBRP" => Some([0xde, 0xe0 + st_i]),
                "FSUBP" => Some([0xde, 0xe8 + st_i]),
                "FDIVRP" => Some([0xde, 0xf0 + st_i]),
                "FDIVP" => Some([0xde, 0xf8 + st_i]),
                _ => None,
            };
            if let Some(b) = enc {
                return Some(EncodeOutput::ok(b.to_vec()));
            }
        }

        // Memory operand forms
        let mem_op: Option<(u8, u8)> = match mn {
            "FLD" | "FST" | "FSTP" | "FILD" | "FIST" | "FISTP" | "FADD" | "FMUL" | "FCOM"
            | "FCOMP" | "FSUB" | "FSUBR" | "FDIV" | "FDIVR" | "FIADD" | "FIMUL" | "FISUB"
            | "FIDIV" => {
                let op = match parse_operand(&operand_groups[0], ctx) {
                    Ok(o) => o,
                    Err(e) => return Some(EncodeOutput::err(e)),
                };
                if let Err(e) = check_operand_resolved(&op, &operand_groups[0], opts.is_pass1, false)
                {
                    return Some(EncodeOutput::err(e));
                }
                if let ParsedOperand::Mem(ref mem) = op {
                    let sz = mem.size.or(mem.sym_size).unwrap_or(4);
                    let pair = match mn {
                        "FLD" => if sz == 8 { (0xdd, 0) } else { (0xd9, 0) },
                        "FST" => if sz == 8 { (0xdd, 2) } else { (0xd9, 2) },
                        "FSTP" => if sz == 8 { (0xdd, 3) } else { (0xd9, 3) },
                        "FILD" => if sz == 2 { (0xdf, 0) } else { (0xdb, 0) },
                        "FIST" => if sz == 2 { (0xdf, 2) } else { (0xdb, 2) },
                        "FISTP" => if sz == 2 { (0xdf, 3) } else { (0xdb, 3) },
                        "FADD" => if sz == 8 { (0xdc, 0) } else { (0xd8, 0) },
                        "FMUL" => if sz == 8 { (0xdc, 1) } else { (0xd8, 1) },
                        "FCOM" => if sz == 8 { (0xdc, 2) } else { (0xd8, 2) },
                        "FCOMP" => if sz == 8 { (0xdc, 3) } else { (0xd8, 3) },
                        "FSUB" => if sz == 8 { (0xdc, 4) } else { (0xd8, 4) },
                        "FSUBR" => if sz == 8 { (0xdc, 5) } else { (0xd8, 5) },
                        "FDIV" => if sz == 8 { (0xdc, 6) } else { (0xd8, 6) },
                        "FDIVR" => if sz == 8 { (0xdc, 7) } else { (0xd8, 7) },
                        "FIADD" => if sz == 2 { (0xde, 0) } else { (0xda, 0) },
                        "FIMUL" => if sz == 2 { (0xde, 1) } else { (0xda, 1) },
                        "FISUB" => if sz == 2 { (0xde, 4) } else { (0xda, 4) },
                        "FIDIV" => if sz == 2 { (0xde, 6) } else { (0xda, 6) },
                        _ => unreachable!(),
                    };
                    let (modrm, disp) = encode_mem_modrm(pair.1, mem, opts.is_pass1);
                    let mut body = vec![pair.0, modrm];
                    body.extend(disp);
                    return Some(emit_with_seg_prefix(Some(mem), body, Vec::new()));
                }
                None
            }
            _ => None,
        };
        let _ = mem_op;
    }

    // Two-operand FPU instructions: ST(0), ST(i) or ST(i), ST(0)
    if operand_groups.len() == 2 {
        if let (Some(dst), Some(src)) = (
            parse_fpu_st_reg(&operand_groups[0]),
            parse_fpu_st_reg(&operand_groups[1]),
        ) {
            let enc: Option<[u8; 2]> = if dst == 0 {
                match mn {
                    "FADD" => Some([0xd8, 0xc0 + src]),
                    "FMUL" => Some([0xd8, 0xc8 + src]),
                    "FSUB" => Some([0xd8, 0xe0 + src]),
                    "FSUBR" => Some([0xd8, 0xe8 + src]),
                    "FDIV" => Some([0xd8, 0xf0 + src]),
                    "FDIVR" => Some([0xd8, 0xf8 + src]),
                    _ => None,
                }
            } else if src == 0 {
                match mn {
                    "FADD" => Some([0xdc, 0xc0 + dst]),
                    "FMUL" => Some([0xdc, 0xc8 + dst]),
                    "FSUBR" => Some([0xdc, 0xe0 + dst]),
                    "FSUB" => Some([0xdc, 0xe8 + dst]),
                    "FDIVR" => Some([0xdc, 0xf0 + dst]),
                    "FDIV" => Some([0xdc, 0xf8 + dst]),
                    "FADDP" => Some([0xde, 0xc0 + dst]),
                    "FMULP" => Some([0xde, 0xc8 + dst]),
                    "FSUBRP" => Some([0xde, 0xe0 + dst]),
                    "FSUBP" => Some([0xde, 0xe8 + dst]),
                    "FDIVRP" => Some([0xde, 0xf0 + dst]),
                    "FDIVP" => Some([0xde, 0xf8 + dst]),
                    _ => None,
                }
            } else {
                None
            };
            if let Some(b) = enc {
                return Some(EncodeOutput::ok(b.to_vec()));
            }
        }
    }

    None
}

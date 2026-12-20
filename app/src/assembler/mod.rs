pub mod emu8086_inc;
pub mod encoder;
pub mod expr;
pub mod lexer;
pub mod preprocessor;

use std::collections::HashMap;

use crate::types::{
    hex2, hex4, phys_addr, AssemblerError, AssemblerResult, BinfConfig, ExeRelocation,
    ListingEntry, OutputFormat, RegisterState, SymbolEntry, VarFormatHint,
};

use self::encoder::{encode_instruction, is_register_name, range_error, EncodeOptions};
use self::expr::{evaluate_expression, ExprContext, ExprSymbolInfo, SymbolKind};
use self::lexer::{
    is_ident_cont, is_ident_start, split_top_level_commas, strip_comments, tokenize, Token,
    TokenKind,
};
use self::preprocessor::{preprocess, PreprocessedLine};

#[derive(Debug, Clone)]
struct SegmentState {
    name: String,
    is_stack: bool,
    para_offset: u16,
    base_org: u16,
    current_offset: u16,
    bytes: Vec<u8>,
}

fn data_directive_size(upper: &str) -> Option<u8> {
    match upper {
        "DB" => Some(1),
        "DW" => Some(2),
        "DD" => Some(4),
        "DQ" => Some(8),
        "DT" => Some(10),
        _ => None,
    }
}

fn infer_data_format_hint(tokens: &[Token], elem_size: u8) -> VarFormatHint {
    let mut has_string = false;
    let mut has_multi_char_string = false;
    let mut has_negative = false;
    let mut hex_count = 0usize;
    let mut bin_count = 0usize;
    let mut num_count = 0usize;

    for (idx, tok) in tokens.iter().enumerate() {
        match tok.kind {
            TokenKind::String => {
                has_string = true;
                if tok.text.chars().count() > 1 {
                    has_multi_char_string = true;
                }
            }
            TokenKind::Number => {
                num_count += 1;
                if idx > 0 && tokens[idx - 1].kind == TokenKind::Minus {
                    has_negative = true;
                }
                let upper = tok.upper.as_str();
                if upper.ends_with('H') || upper.starts_with("0X") {
                    hex_count += 1;
                } else if upper.ends_with('B') || upper.starts_with("0B") {
                    bin_count += 1;
                }
            }
            _ => {}
        }
    }

    if elem_size == 1 && has_string {
        return if has_multi_char_string {
            VarFormatHint::String
        } else {
            VarFormatHint::Ascii
        };
    }
    if has_negative {
        return VarFormatHint::Signed;
    }
    if num_count > 0 {
        if hex_count > 0 && hex_count >= bin_count && hex_count * 2 >= num_count {
            return VarFormatHint::Hex;
        }
        if bin_count > 0 && bin_count * 2 >= num_count {
            return VarFormatHint::Bin;
        }
        return VarFormatHint::Unsigned;
    }
    VarFormatHint::Default
}

fn prefix_byte(upper: &str) -> Option<u8> {
    match upper {
        "ES" => Some(0x26),
        "CS" => Some(0x2e),
        "SS" => Some(0x36),
        "DS" => Some(0x3e),
        "LOCK" => Some(0xf0),
        "REPNE" | "REPNZ" => Some(0xf2),
        "REP" | "REPE" | "REPZ" => Some(0xf3),
        _ => None,
    }
}

struct DupResult {
    bytes: Vec<u8>,
    count: usize,
    error: Option<String>,
}

fn expand_dup_tokens(
    tokens: &[Token],
    size: u8,
    ctx: &ExprContext,
    is_pass1: bool,
) -> DupResult {
    let groups = split_top_level_commas(tokens);
    let mut out: Vec<u8> = Vec::new();

    for grp in &groups {
        if grp.is_empty() {
            continue;
        }

        // Check for `<count> DUP ( <inner> )`
        let mut dup_idx: Option<usize> = None;
        let mut depth: usize = 0;
        for (i, tok) in grp.iter().enumerate() {
            if tok.kind == TokenKind::LParen || tok.kind == TokenKind::LBracket {
                depth += 1;
            } else if (tok.kind == TokenKind::RParen || tok.kind == TokenKind::RBracket)
                && depth > 0
            {
                depth -= 1;
            } else if depth == 0 && tok.kind == TokenKind::Ident && tok.upper == "DUP" {
                dup_idx = Some(i);
                break;
            }
        }

        if let Some(didx) = dup_idx {
            if didx > 0 {
                let count_res = evaluate_expression(&grp[..didx], ctx);
                let count: usize = if count_res.resolved {
                    count_res.value.max(0) as usize
                } else if is_pass1 {
                    1
                } else {
                    0
                };
                if !count_res.resolved && !is_pass1 {
                    return DupResult {
                        bytes: Vec::new(),
                        count: 0,
                        error: Some("Unresolved DUP count".to_string()),
                    };
                }
                let rest = &grp[didx + 1..];
                if rest.len() < 2
                    || rest[0].kind != TokenKind::LParen
                    || rest[rest.len() - 1].kind != TokenKind::RParen
                {
                    return DupResult {
                        bytes: Vec::new(),
                        count: 0,
                        error: Some("DUP requires parentheses (...)".to_string()),
                    };
                }
                let inner = &rest[1..rest.len() - 1];
                let inner_expanded = expand_dup_tokens(inner, size, ctx, is_pass1);
                if inner_expanded.error.is_some() {
                    return inner_expanded;
                }
                if count
                    .saturating_mul(inner_expanded.bytes.len())
                    .saturating_add(out.len())
                    > 0x110000
                {
                    return DupResult {
                        bytes: Vec::new(),
                        count: 0,
                        error: Some("DUP allocation exceeds 1MB limit".to_string()),
                    };
                }
                for _ in 0..count {
                    out.extend_from_slice(&inner_expanded.bytes);
                }
                continue;
            }
        }

        // Single `?` -> zero-initialized `size` bytes
        if grp.len() == 1 && grp[0].kind == TokenKind::Question {
            for _ in 0..size {
                out.push(0);
            }
            continue;
        }

        // String literal inside DB -> raw ASCII bytes
        if size == 1 && grp.len() == 1 && grp[0].kind == TokenKind::String {
            for ch in grp[0].text.chars() {
                out.push((ch as u32 & 0xff) as u8);
            }
            continue;
        }

        // Expression
        let expr_res = evaluate_expression(grp, ctx);
        if !expr_res.resolved && !is_pass1 {
            let joined = grp
                .iter()
                .map(|t| t.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            return DupResult {
                bytes: Vec::new(),
                count: 0,
                error: Some(format!("Unresolved data expression '{}'", joined)),
            };
        }
        let val = expr_res.value;
        // DB takes 0FFFFh as -1, unlike an instruction: the original does too.
        let sign_extended = size == 1 && (0xff80..=0xffff).contains(&val);
        if size <= 2 && !is_pass1 && !sign_extended {
            if let Some(e) = range_error(val, size as u8, grp) {
                return DupResult { bytes: Vec::new(), count: 0, error: Some(e) };
            }
        }
        for byte_idx in 0..(size as usize) {
            let b = if byte_idx < 8 {
                ((val as u64 >> (byte_idx * 8)) & 0xff) as u8
            } else if val < 0 {
                0xff
            } else {
                0x00
            };
            out.push(b);
        }
    }

    let count = (out.len() / size as usize).max(1);
    DupResult {
        bytes: out,
        count,
        error: None,
    }
}

fn starts_with_label_colon(clean_src: &str) -> bool {
    let mut chars = clean_src.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !is_ident_start(first) {
        return false;
    }
    let mut rest = chars.as_str();
    while let Some(ch) = rest.chars().next() {
        if is_ident_cont(ch) {
            rest = &rest[ch.len_utf8()..];
        } else {
            break;
        }
    }
    rest.trim_start().starts_with(':')
}

fn format_listing_text(
    entries: &[ListingEntry],
    program_name: Option<&str>,
    format: OutputFormat,
    binary: &[u8],
    relocs: &[ExeRelocation],
) -> String {
    let mut lines: Vec<String> = Vec::new();
    let label = format!("{}.{}_", program_name.unwrap_or("noname"), format.as_str());
    lines.push("EMU8086 GENERATED LISTING. MACHINE CODE <- SOURCE.".to_string());
    lines.push(" ".to_string());
    lines.push(format!("{} -- emu8086 assembler version: 4.08  ", label));
    lines.push(" ".to_string());
    lines.push(
        "==================================================================================================="
            .to_string(),
    );
    lines.push("[LINE]     LOC: MACHINE CODE                          SOURCE".to_string());
    lines.push(
        "==================================================================================================="
            .to_string(),
    );
    lines.push(" ".to_string());

    for e in entries {
        let line_tag = format!("[{:>4}]", e.line);
        let clean_src = strip_comments(&e.source).trim();
        let has_loc = !e.bytes.is_empty() || starts_with_label_colon(clean_src);
        let loc_tag = if has_loc {
            format!("{:>8}:", hex4(e.offset))
        } else {
            "        :".to_string()
        };

        if e.bytes.is_empty() {
            lines.push(format!("{} {} {:<38}{}", line_tag, loc_tag, "", e.source));
            continue;
        }

        let first_end = e.bytes.len().min(12);
        let first_chunk = e.bytes[..first_end]
            .iter()
            .map(|&b| hex2(b))
            .collect::<Vec<_>>()
            .join(" ");
        lines.push(format!(
            "{} {} {:<38}{}",
            line_tag, loc_tag, first_chunk, e.source
        ));

        let mut off = 12;
        while off < e.bytes.len() {
            let end = (off + 12).min(e.bytes.len());
            let chunk = e.bytes[off..end]
                .iter()
                .map(|&b| hex2(b))
                .collect::<Vec<_>>()
                .join(" ");
            lines.push(format!("{:<16}{}", "", chunk));
            off += 12;
        }
    }

    if format == OutputFormat::Exe && binary.len() >= 0x200 {
        lines.push(" ".to_string());
        lines.push(
            "==================================================================================================="
                .to_string(),
        );
        lines.push(" ".to_string());
        lines.push("EXE HEADER - bytes from 0000 to 01FF inclusive.".to_string());
        lines.push(" ".to_string());
        let header_end = binary.len().min(0x1c + relocs.len() * 4);
        for (i, &b) in binary.iter().take(header_end).enumerate() {
            lines.push(format!("{}: {}", hex4(i as u16), hex2(b)));
        }
        if header_end < 0x200 {
            lines.push(format!(
                "{} to 01FF  -   reserved relocation area  (00)",
                hex4(header_end as u16)
            ));
        }
    }

    lines.push(" ".to_string());
    lines.push(
        "==================================================================================================="
            .to_string(),
    );
    lines.join("\n")
}

fn format_symbol_text(
    symbols: &[SymbolEntry],
    program_name: Option<&str>,
    format: OutputFormat,
) -> String {
    let label = format!("{}.{}_", program_name.unwrap_or("noname"), format.as_str());
    let mut lines: Vec<String> = Vec::new();
    lines.push(format!(
        "< THE SYMBOL TABLE >  {}  --  emu8086 assembler version: 4.08 ",
        label
    ));
    lines.push(
        "==================================================================================================="
            .to_string(),
    );
    lines.push("Name                     \tOffset    \tSize      \tType      \tSegment   ".to_string());
    lines.push(
        "==================================================================================================="
            .to_string(),
    );

    for sym in symbols {
        let name_col = format!("{:<25}", sym.name);
        let mut off_col = format!("{:0>5}", hex4(sym.offset));
        let mut size_col = sym.size.to_string();
        let mut type_col = sym.kind.to_ascii_uppercase();
        let mut seg_col = if sym.segment_name.is_empty() {
            "(NOSEG)".to_string()
        } else {
            sym.segment_name.clone()
        };

        match sym.kind.as_str() {
            "segment" => {
                off_col = format!("{:0>5}", hex4(sym.segment));
                size_col = "-5".to_string();
                type_col = "SEGMENT".to_string();
                seg_col = "(ITSELF)".to_string();
            }
            "label" => {
                size_col = "-1".to_string();
                type_col = "LABEL".to_string();
            }
            "proc" => {
                size_col = "-2".to_string();
                type_col = "NEAR".to_string();
            }
            "equ" => {
                off_col = format!("{:0>5}", hex4((sym.value.unwrap_or(0) & 0xffff) as u16));
                size_col = "0".to_string();
                type_col = "NUMBER".to_string();
            }
            "var" => {
                size_col = sym.size.to_string();
                type_col = "VAR".to_string();
            }
            _ => {}
        }

        lines.push(format!(
            "{}\t{:<10}\t{:<10}\t{:<10}\t{:<10}",
            name_col, off_col, size_col, type_col, seg_col
        ));
    }

    lines.push(
        "==================================================================================================="
            .to_string(),
    );
    lines.push("< END >".to_string());
    lines.join("\n")
}

fn is_word_boundary_after(s: &str) -> bool {
    s.is_empty()
        || !s
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

fn contains_word_stack(upper: &str) -> bool {
    let bytes = upper.as_bytes();
    let needle = b"STACK";
    if bytes.len() < needle.len() {
        return false;
    }
    for i in 0..=bytes.len() - needle.len() {
        if &bytes[i..i + needle.len()] == needle {
            let before_ok = i == 0 || !(bytes[i - 1].is_ascii_alphanumeric() || bytes[i - 1] == b'_');
            let after_idx = i + needle.len();
            let after_ok = after_idx == bytes.len()
                || !(bytes[after_idx].is_ascii_alphanumeric() || bytes[after_idx] == b'_');
            if before_ok && after_ok {
                return true;
            }
        }
    }
    false
}

/// Matches `^(?:[A-Za-z_@?][A-Za-z0-9_@$?]*\s+SEGMENT\b|SEGMENT\s+[A-Za-z_@?]|\.STACK\b|\.MODEL\b)`
fn is_exe_segment_directive(upper: &str) -> bool {
    if let Some(rest) = upper.strip_prefix(".STACK") {
        if is_word_boundary_after(rest) {
            return true;
        }
    }
    if let Some(rest) = upper.strip_prefix(".MODEL") {
        if is_word_boundary_after(rest) {
            return true;
        }
    }
    if let Some(rest) = upper.strip_prefix("SEGMENT") {
        if rest.chars().next().is_some_and(|c| c.is_whitespace()) {
            let after_ws = rest.trim_start();
            if after_ws.chars().next().is_some_and(is_ident_start) {
                return true;
            }
        }
    }
    let mut chars = upper.char_indices();
    if let Some((_, first)) = chars.next() {
        if is_ident_start(first) {
            let mut end = first.len_utf8();
            for (idx, ch) in chars {
                if is_ident_cont(ch) {
                    end = idx + ch.len_utf8();
                } else {
                    break;
                }
            }
            let rest = &upper[end..];
            if rest.chars().next().is_some_and(|c| c.is_whitespace()) {
                let after_ws = rest.trim_start();
                if let Some(after_seg) = after_ws.strip_prefix("SEGMENT") {
                    if is_word_boundary_after(after_seg) {
                        return true;
                    }
                }
            }
        }
    }
    false
}

#[derive(Debug, Clone)]
struct LineLayoutState {
    wide_jump: bool,
}

struct PassReloc {
    seg_name: String,
    offset: u16,
}

struct PassOutput {
    segments: Vec<SegmentState>,
    relocations: Vec<PassReloc>,
    listing: Vec<ListingEntry>,
    entry_seg_name: String,
    entry_offset: u16,
    first_user_org: Option<u16>,
    size_changed: bool,
    pass_errors: Vec<AssemblerError>,
}

fn register_symbol(
    symbols_map: &mut HashMap<String, ExprSymbolInfo>,
    symbol_order: &mut Vec<String>,
    info: ExprSymbolInfo,
) {
    let key = info.name.to_ascii_uppercase();
    if !symbols_map.contains_key(&key) {
        symbol_order.push(key.clone());
    }
    symbols_map.insert(key, info);
}

fn record_symbol_decl(
    declared_in_pass: &mut std::collections::HashSet<String>,
    pass_errors: &mut Vec<AssemblerError>,
    is_pass1: bool,
    line_num: usize,
    name: &str,
) {
    let key = name.to_ascii_uppercase();
    if !declared_in_pass.insert(key) && !is_pass1 {
        pass_errors.push(AssemblerError {
            line: line_num,
            column: None,
            message: format!("duplicate declaration of: {}", name),
            severity: "error".to_string(),
        });
    }
}

#[allow(clippy::too_many_arguments)]
fn run_pass(
    is_pass1: bool,
    format: OutputFormat,
    prep_lines: &[PreprocessedLine],
    load_segment_directive: Option<u16>,
    symbols_map: &mut HashMap<String, ExprSymbolInfo>,
    symbol_order: &mut Vec<String>,
    line_states: &mut [LineLayoutState],
    prev_line_sizes: &mut [isize],
) -> PassOutput {
    let mut segments_map: HashMap<String, SegmentState> = HashMap::new();
    let mut segment_order: Vec<String> = Vec::new();
    let mut relocations: Vec<PassReloc> = Vec::new();
    let mut listing: Vec<ListingEntry> = Vec::new();
    let mut pass_errors: Vec<AssemblerError> = Vec::new();

    let mut default_radix: u8 = 10;
    let mut first_user_org: Option<u16> = None;
    let mut entry_label: Option<String> = None;
    let mut stop_assembly = false;
    let mut in_far_proc = false;
    let mut text_equs: HashMap<String, Vec<Token>> = HashMap::new();
    let mut declared_in_pass: std::collections::HashSet<String> = std::collections::HashSet::new();

    let ensure_segment = |segments_map: &mut HashMap<String, SegmentState>,
                          segment_order: &mut Vec<String>,
                          symbols_map: &HashMap<String, ExprSymbolInfo>,
                          name: &str,
                          is_stack: bool|
     -> String {
        let key = name.to_ascii_uppercase();
        if let Some(seg) = segments_map.get_mut(&key) {
            if is_stack {
                seg.is_stack = true;
            }
        } else {
            let para_offset = symbols_map
                .get(&key)
                .filter(|s| s.kind == SymbolKind::Segment)
                .map(|s| s.segment_para)
                .unwrap_or(0);
            let default_org = if format == OutputFormat::Com && key == "(NOSEG)" {
                0x0100
            } else {
                0
            };
            segments_map.insert(
                key.clone(),
                SegmentState {
                    name: key.clone(),
                    is_stack,
                    para_offset,
                    base_org: default_org,
                    current_offset: default_org,
                    bytes: Vec::new(),
                },
            );
            segment_order.push(key.clone());
        }
        key
    };

    let mut active_seg_key = ensure_segment(
        &mut segments_map,
        &mut segment_order,
        symbols_map,
        "(NOSEG)",
        false,
    );

    let mut size_changed = false;

    for (li, pl) in prep_lines.iter().enumerate() {
        if stop_assembly {
            break;
        }

        let start_offset = segments_map[&active_seg_key].current_offset;
        let mut emitted_bytes: Vec<u8> = Vec::new();

        let record_listing = |listing: &mut Vec<ListingEntry>,
                              seg: &SegmentState,
                              bytes: &[u8]| {
            if !pl.from_include || pl.from_macro {
                if !pl.from_include || (pl.from_macro && pl.line_num > 0) {
                    listing.push(ListingEntry {
                        line: pl.line_num,
                        segment: seg.para_offset,
                        offset: start_offset,
                        phys_addr: phys_addr(seg.para_offset, start_offset) as u32,
                        bytes: bytes.to_vec(),
                        source: if pl.from_macro {
                            format!("  {}", pl.clean)
                        } else {
                            pl.source.clone()
                        },
                    });
                }
            }
        };

        if pl.clean.is_empty() {
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        let raw_tokens = tokenize(&pl.clean, default_radix);
        if raw_tokens.is_empty() {
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }
        let is_equ_def = raw_tokens.len() >= 3
            && raw_tokens[0].kind == TokenKind::Ident
            && ((raw_tokens[1].kind == TokenKind::Ident && raw_tokens[1].upper == "EQU")
                || raw_tokens[1].kind == TokenKind::Eq);
        let tokens: Vec<Token> = if text_equs.is_empty() {
            raw_tokens
        } else {
            let mut out = Vec::with_capacity(raw_tokens.len());
            for (idx, tok) in raw_tokens.into_iter().enumerate() {
                if is_equ_def && idx == 0 {
                    out.push(tok);
                    continue;
                }
                if tok.kind == TokenKind::Ident {
                    if let Some(repl) = text_equs.get(&tok.upper) {
                        out.extend(repl.iter().cloned());
                        continue;
                    }
                }
                out.push(tok);
            }
            out
        };

        let mut cursor: usize = 0;

        // 1. Handle .RADIX <2|8|10|16>
        if tokens[0].kind == TokenKind::Dot && tokens.get(1).is_some_and(|t| t.upper == "RADIX") {
            let seg = &segments_map[&active_seg_key];
            let ctx = ExprContext {
                current_offset: seg.current_offset,
                current_segment_name: &seg.name,
                current_segment_para: seg.para_offset,
                symbols: symbols_map,
            };
            let r = evaluate_expression(&tokens[2..], &ctx).value;
            if r == 2 || r == 8 || r == 10 || r == 16 {
                default_radix = r as u8;
            } else {
                pass_errors.push(AssemblerError {
                    line: pl.line_num,
                    column: None,
                    message: format!("Invalid .RADIX {}", r),
                    severity: "error".to_string(),
                });
            }
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        // 2. Simplified segment & CPU/org dot-directives (.MODEL, .STACK, .DATA, .CODE, .STARTUP, .EXIT, .8086/.186/.286/.386)
        if tokens[0].kind == TokenKind::Dot
            && tokens
                .get(1)
                .is_some_and(|t| t.kind == TokenKind::Ident || t.kind == TokenKind::Number)
        {
            let dir = tokens[1].upper.as_str();
            if matches!(
                dir,
                "MODEL" | "8086" | "186" | "286" | "386" | "486" | "586" | "SALL" | "LALL" | "XALL"
            ) {
                record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
                continue;
            }
            if dir == "DATA" {
                if format != OutputFormat::Exe {
                    // In .COM / flat files without .MODEL, emu8086 treats `.data` as `JMP CODE` (short 2-byte jump over data to `.code`)
                    let target_off = symbols_map
                        .get("CODE")
                        .map(|s| s.offset as i64)
                        .unwrap_or(start_offset as i64 + 2);
                    let rel = target_off - (start_offset as i64 + 2);
                    let jmp_bytes = vec![0xeb, (rel & 0xff) as u8];
                    let seg = segments_map.get_mut(&active_seg_key).unwrap();
                    seg.bytes.extend_from_slice(&jmp_bytes);
                    seg.current_offset = seg.current_offset.wrapping_add(2);
                    emitted_bytes.extend_from_slice(&jmp_bytes);
                    record_listing(&mut listing, &segments_map[&active_seg_key], &emitted_bytes);
                    continue;
                }
                active_seg_key = ensure_segment(
                    &mut segments_map,
                    &mut segment_order,
                    symbols_map,
                    "DATA",
                    false,
                );
                let prev_para = symbols_map
                    .get("DATA")
                    .map(|s| s.segment_para)
                    .unwrap_or(0);
                register_symbol(
                    symbols_map,
                    symbol_order,
                    ExprSymbolInfo {
                        name: "DATA".to_string(),
                        kind: SymbolKind::Segment,
                        offset: 0,
                        segment_name: "DATA".to_string(),
                        segment_para: prev_para,
                        size: 2,
                        elements: 1,
                        value: None,
                        line: pl.line_num,
                        format_hint: VarFormatHint::Default,
                    },
                );
                record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
                continue;
            }
            if dir == "CODE" {
                if format != OutputFormat::Exe {
                    let seg = &segments_map[&active_seg_key];
                    register_symbol(
                        symbols_map,
                        symbol_order,
                        ExprSymbolInfo {
                            name: "CODE".to_string(),
                            kind: SymbolKind::Label,
                            offset: seg.current_offset,
                            segment_name: seg.name.clone(),
                            segment_para: seg.para_offset,
                            size: 1,
                            elements: 1,
                            value: None,
                            line: pl.line_num,
                            format_hint: VarFormatHint::Default,
                        },
                    );
                    record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
                    continue;
                }
                let seg_name = tokens
                    .get(2)
                    .filter(|t| t.kind == TokenKind::Ident)
                    .map(|t| t.upper.clone())
                    .unwrap_or_else(|| "CODE".to_string());
                active_seg_key = ensure_segment(
                    &mut segments_map,
                    &mut segment_order,
                    symbols_map,
                    &seg_name,
                    false,
                );
                let prev_para = symbols_map
                    .get(&seg_name)
                    .map(|s| s.segment_para)
                    .unwrap_or(0);
                register_symbol(
                    symbols_map,
                    symbol_order,
                    ExprSymbolInfo {
                        name: seg_name.clone(),
                        kind: SymbolKind::Segment,
                        offset: 0,
                        segment_name: seg_name,
                        segment_para: prev_para,
                        size: 2,
                        elements: 1,
                        value: None,
                        line: pl.line_num,
                        format_hint: VarFormatHint::Default,
                    },
                );
                record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
                continue;
            }
            if dir == "STACK" {
                active_seg_key = ensure_segment(
                    &mut segments_map,
                    &mut segment_order,
                    symbols_map,
                    "STACK",
                    true,
                );
                let stack_bytes = if tokens.len() > 2 {
                    let seg = &segments_map[&active_seg_key];
                    let ctx = ExprContext {
                        current_offset: seg.current_offset,
                        current_segment_name: &seg.name,
                        current_segment_para: seg.para_offset,
                        symbols: symbols_map,
                    };
                    evaluate_expression(&tokens[2..], &ctx).value
                } else {
                    256
                };
                let cnt = stack_bytes.max(2) as usize;
                {
                    let seg = segments_map.get_mut(&active_seg_key).unwrap();
                    // emu8086.exe v4.08 fills .STACK space with 'T'
                    seg.bytes.resize(seg.bytes.len() + cnt, b'T');
                    seg.current_offset = seg.current_offset.wrapping_add(cnt as u16);
                }
                emitted_bytes.resize(cnt, b'T');
                let prev_para = symbols_map
                    .get("STACK")
                    .map(|s| s.segment_para)
                    .unwrap_or(0);
                register_symbol(
                    symbols_map,
                    symbol_order,
                    ExprSymbolInfo {
                        name: "STACK".to_string(),
                        kind: SymbolKind::Segment,
                        offset: 0,
                        segment_name: "STACK".to_string(),
                        segment_para: prev_para,
                        size: 2,
                        elements: 1,
                        value: None,
                        line: pl.line_num,
                        format_hint: VarFormatHint::Default,
                    },
                );
                record_listing(&mut listing, &segments_map[&active_seg_key], &emitted_bytes);
                continue;
            }
            if dir == "STARTUP" {
                if let Some(data_sym) = symbols_map.get("DATA") {
                    let para = data_sym.segment_para;
                    let b = [0xb8, (para & 0xff) as u8, (para >> 8) as u8, 0x8e, 0xd8];
                    let seg = segments_map.get_mut(&active_seg_key).unwrap();
                    relocations.push(PassReloc {
                        seg_name: seg.name.clone(),
                        offset: seg.current_offset.wrapping_add(1),
                    });
                    seg.bytes.extend_from_slice(&b);
                    seg.current_offset = seg.current_offset.wrapping_add(b.len() as u16);
                    emitted_bytes.extend_from_slice(&b);
                }
                record_listing(&mut listing, &segments_map[&active_seg_key], &emitted_bytes);
                continue;
            }
            if dir == "EXIT" {
                let code: u8 = if tokens.len() > 2 {
                    let seg = &segments_map[&active_seg_key];
                    let ctx = ExprContext {
                        current_offset: seg.current_offset,
                        current_segment_name: &seg.name,
                        current_segment_para: seg.para_offset,
                        symbols: symbols_map,
                    };
                    (evaluate_expression(&tokens[2..], &ctx).value & 0xff) as u8
                } else {
                    0x00
                };
                let b = [0xb8, code, 0x4c, 0xcd, 0x21];
                {
                    let seg = segments_map.get_mut(&active_seg_key).unwrap();
                    seg.bytes.extend_from_slice(&b);
                    seg.current_offset = seg.current_offset.wrapping_add(b.len() as u16);
                }
                emitted_bytes.extend_from_slice(&b);
                record_listing(&mut listing, &segments_map[&active_seg_key], &emitted_bytes);
                continue;
            }
        }

        // 3. ASSUME / TITLE / PAGE / SUBTTL / EVEN / ALIGN
        if tokens[0].kind == TokenKind::Ident
            && (tokens[0].upper == "ASSUME"
                || (matches!(tokens[0].upper.as_str(), "TITLE" | "PAGE" | "SUBTTL")
                    && !tokens.get(1).is_some_and(|t| {
                        t.kind == TokenKind::Colon
                            || data_directive_size(&t.upper).is_some()
                            || t.upper == "EQU"
                            || t.kind == TokenKind::Eq
                            || t.upper == "PROC"
                            || t.upper == "SEGMENT"
                    })))
        {
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        if tokens[0].kind == TokenKind::Ident && tokens[0].upper == "EVEN" {
            let seg = segments_map.get_mut(&active_seg_key).unwrap();
            if (seg.current_offset & 1) != 0 {
                seg.bytes.push(0x90);
                seg.current_offset = seg.current_offset.wrapping_add(1);
                emitted_bytes.push(0x90);
            }
            record_listing(&mut listing, &segments_map[&active_seg_key], &emitted_bytes);
            continue;
        }

        if tokens[0].kind == TokenKind::Ident && tokens[0].upper == "ALIGN" {
            let align_val = if tokens.len() > 1 {
                let seg = &segments_map[&active_seg_key];
                let ctx = ExprContext {
                    current_offset: seg.current_offset,
                    current_segment_name: &seg.name,
                    current_segment_para: seg.para_offset,
                    symbols: symbols_map,
                };
                evaluate_expression(&tokens[1..], &ctx).value
            } else {
                2
            };
            if align_val > 1 && align_val <= 0x8000 {
                let av = align_val as u16;
                let seg = segments_map.get_mut(&active_seg_key).unwrap();
                while seg.current_offset % av != 0 {
                    seg.bytes.push(0x90);
                    seg.current_offset = seg.current_offset.wrapping_add(1);
                    emitted_bytes.push(0x90);
                }
            }
            record_listing(&mut listing, &segments_map[&active_seg_key], &emitted_bytes);
            continue;
        }

        // 4. ORG expr / .ORG expr
        let org_expr_start = if tokens[0].kind == TokenKind::Ident && tokens[0].upper == "ORG" {
            Some(1)
        } else if tokens[0].kind == TokenKind::Dot
            && tokens
                .get(1)
                .is_some_and(|t| t.kind == TokenKind::Ident && t.upper == "ORG")
        {
            Some(2)
        } else {
            None
        };
        if let Some(expr_start) = org_expr_start {
            let new_org = {
                let seg = &segments_map[&active_seg_key];
                let ctx = ExprContext {
                    current_offset: seg.current_offset,
                    current_segment_name: &seg.name,
                    current_segment_para: seg.para_offset,
                    symbols: symbols_map,
                };
                (evaluate_expression(&tokens[expr_start..], &ctx).value & 0xffff) as u16
            };
            let seg = segments_map.get_mut(&active_seg_key).unwrap();
            if seg.bytes.is_empty() && seg.current_offset == seg.base_org {
                seg.base_org = new_org;
                seg.current_offset = new_org;
                if first_user_org.is_none() {
                    first_user_org = Some(new_org);
                }
            } else if new_org > seg.current_offset {
                let pad = (new_org - seg.current_offset) as usize;
                seg.bytes.resize(seg.bytes.len() + pad, 0);
                seg.current_offset = new_org;
            } else {
                seg.current_offset = new_org;
            }
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        // 5. END [entry_label]
        if tokens[0].kind == TokenKind::Ident && tokens[0].upper == "END" {
            if tokens.len() > 1 && tokens[1].kind == TokenKind::Ident {
                entry_label = Some(tokens[1].upper.clone());
            }
            stop_assembly = true;
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        // 6. SEGMENT / ENDS
        if tokens[0].kind == TokenKind::Ident
            && tokens[0].upper == "SEGMENT"
            && tokens.get(1).is_some_and(|t| t.kind == TokenKind::Ident)
        {
            let seg_name = tokens[1].upper.clone();
            let is_stack = seg_name == "STACK" || tokens.iter().any(|t| t.upper == "STACK");
            active_seg_key = ensure_segment(
                &mut segments_map,
                &mut segment_order,
                symbols_map,
                &seg_name,
                is_stack,
            );
            let prev_para = symbols_map
                .get(&seg_name)
                .map(|s| s.segment_para)
                .unwrap_or(0);
            register_symbol(
                symbols_map,
                symbol_order,
                ExprSymbolInfo {
                    name: seg_name.clone(),
                    kind: SymbolKind::Segment,
                    offset: 0,
                    segment_name: seg_name,
                    segment_para: prev_para,
                    size: 2,
                    elements: 1,
                    value: None,
                    line: pl.line_num,
                    format_hint: VarFormatHint::Default,
                },
            );
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        if tokens.len() >= 2
            && tokens[0].kind == TokenKind::Ident
            && tokens[1].kind == TokenKind::Ident
            && tokens[1].upper == "SEGMENT"
        {
            let seg_name = tokens[0].upper.clone();
            let is_stack = seg_name == "STACK" || tokens[2..].iter().any(|t| t.upper == "STACK");
            active_seg_key = ensure_segment(
                &mut segments_map,
                &mut segment_order,
                symbols_map,
                &seg_name,
                is_stack,
            );
            let prev_para = symbols_map
                .get(&seg_name)
                .map(|s| s.segment_para)
                .unwrap_or(0);
            register_symbol(
                symbols_map,
                symbol_order,
                ExprSymbolInfo {
                    name: seg_name.clone(),
                    kind: SymbolKind::Segment,
                    offset: 0,
                    segment_name: seg_name,
                    segment_para: prev_para,
                    size: 2,
                    elements: 1,
                    value: None,
                    line: pl.line_num,
                    format_hint: VarFormatHint::Default,
                },
            );
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        if (tokens[0].kind == TokenKind::Ident && tokens[0].upper == "ENDS")
            || (tokens.len() >= 2
                && tokens[1].kind == TokenKind::Ident
                && tokens[1].upper == "ENDS")
        {
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        // 7. PROC / ENDP
        if tokens.len() >= 2
            && tokens[0].kind == TokenKind::Ident
            && tokens[1].kind == TokenKind::Ident
            && tokens[1].upper == "PROC"
        {
            let proc_name = tokens[0].upper.clone();
            record_symbol_decl(
                &mut declared_in_pass,
                &mut pass_errors,
                is_pass1,
                pl.line_num,
                &proc_name,
            );
            in_far_proc = tokens[2..].iter().any(|t| t.upper == "FAR");
            let seg = &segments_map[&active_seg_key];
            let seg_para = symbols_map
                .get(&seg.name)
                .map(|s| s.segment_para)
                .unwrap_or(seg.para_offset);
            register_symbol(
                symbols_map,
                symbol_order,
                ExprSymbolInfo {
                    name: proc_name,
                    kind: SymbolKind::Proc,
                    offset: seg.current_offset,
                    segment_name: seg.name.clone(),
                    segment_para: seg_para,
                    size: 2,
                    elements: 1,
                    value: None,
                    line: pl.line_num,
                    format_hint: VarFormatHint::Default,
                },
            );
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        if (tokens[0].kind == TokenKind::Ident && tokens[0].upper == "ENDP")
            || (tokens.len() >= 2
                && tokens[1].kind == TokenKind::Ident
                && tokens[1].upper == "ENDP")
        {
            in_far_proc = false;
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        // 8. EQU / = constant definitions (`NAME EQU expr` or `NAME = expr`)
        if tokens.len() >= 3
            && tokens[0].kind == TokenKind::Ident
            && ((tokens[1].kind == TokenKind::Ident && tokens[1].upper == "EQU")
                || tokens[1].kind == TokenKind::Eq)
        {
            let sym_name = tokens[0].upper.clone();
            let is_reassignable = tokens[1].kind == TokenKind::Eq;
            if !is_reassignable {
                record_symbol_decl(
                    &mut declared_in_pass,
                    &mut pass_errors,
                    is_pass1,
                    pl.line_num,
                    &sym_name,
                );
            }
            let rhs = &tokens[2..];
            let is_text_equ = tokens[1].kind == TokenKind::Ident
                && tokens[1].upper == "EQU"
                && rhs.iter().any(|t| {
                    t.kind == TokenKind::Comma
                        || (t.kind == TokenKind::String && t.text.chars().count() > 4)
                });
            if is_text_equ {
                text_equs.insert(sym_name, rhs.to_vec());
                record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
                continue;
            }
            let seg = &segments_map[&active_seg_key];
            let val_res = {
                let ctx = ExprContext {
                    current_offset: seg.current_offset,
                    current_segment_name: &seg.name,
                    current_segment_para: seg.para_offset,
                    symbols: symbols_map,
                };
                evaluate_expression(rhs, &ctx)
            };
            if !val_res.resolved {
                if tokens[1].kind == TokenKind::Ident && tokens[1].upper == "EQU" {
                    text_equs.insert(sym_name, rhs.to_vec());
                    record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
                    continue;
                }
                if !is_pass1 {
                    pass_errors.push(AssemblerError {
                        line: pl.line_num,
                        column: None,
                        message: format!("Unresolved EQU expression for '{}'", sym_name),
                        severity: "error".to_string(),
                    });
                }
            }
            let seg_name = seg.name.clone();
            let seg_para = seg.para_offset;
            register_symbol(
                symbols_map,
                symbol_order,
                ExprSymbolInfo {
                    name: sym_name,
                    kind: SymbolKind::Equ,
                    offset: (val_res.value & 0xffff) as u16,
                    value: Some(val_res.value),
                    segment_name: seg_name,
                    segment_para: seg_para,
                    size: 2,
                    elements: 1,
                    line: pl.line_num,
                    format_hint: VarFormatHint::Default,
                },
            );
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        // 9. Label prefix (`label:` ...), unless it's a segment override (`cs: mov ...`)
        let mut last_colon_label: Option<String> = None;
        while cursor + 1 < tokens.len()
            && tokens[cursor].kind == TokenKind::Ident
            && tokens[cursor + 1].kind == TokenKind::Colon
            && !is_register_name(&tokens[cursor].upper)
        {
            let lbl_name = tokens[cursor].upper.clone();
            last_colon_label = Some(lbl_name.clone());
            record_symbol_decl(
                &mut declared_in_pass,
                &mut pass_errors,
                is_pass1,
                pl.line_num,
                &lbl_name,
            );
            let next_is_data_dir = tokens
                .get(cursor + 2)
                .is_some_and(|t| t.kind == TokenKind::Ident && data_directive_size(&t.upper).is_some());
            if !next_is_data_dir {
                let seg = &segments_map[&active_seg_key];
                let seg_para = symbols_map
                    .get(&seg.name)
                    .map(|s| s.segment_para)
                    .unwrap_or(seg.para_offset);
                register_symbol(
                    symbols_map,
                    symbol_order,
                    ExprSymbolInfo {
                        name: lbl_name,
                        kind: SymbolKind::Label,
                        offset: seg.current_offset,
                        segment_name: seg.name.clone(),
                        segment_para: seg_para,
                        size: 1,
                        elements: 1,
                        value: None,
                        line: pl.line_num,
                        format_hint: VarFormatHint::Default,
                    },
                );
            }
            cursor += 2;
        }

        // `label LABEL BYTE|WORD|NEAR|FAR`
        if cursor + 2 < tokens.len()
            && tokens[cursor].kind == TokenKind::Ident
            && tokens[cursor + 1].kind == TokenKind::Ident
            && tokens[cursor + 1].upper == "LABEL"
        {
            let lbl_name = tokens[cursor].upper.clone();
            record_symbol_decl(
                &mut declared_in_pass,
                &mut pass_errors,
                is_pass1,
                pl.line_num,
                &lbl_name,
            );
            let type_tok = tokens[cursor + 2].upper.as_str();
            let sz: u8 = match type_tok {
                "BYTE" => 1,
                "DWORD" => 4,
                "QWORD" => 8,
                "TBYTE" => 10,
                _ => 2,
            };
            let kind = if type_tok == "NEAR" || type_tok == "FAR" {
                SymbolKind::Label
            } else {
                SymbolKind::Var
            };
            let seg = &segments_map[&active_seg_key];
            let seg_para = symbols_map
                .get(&seg.name)
                .map(|s| s.segment_para)
                .unwrap_or(seg.para_offset);
            register_symbol(
                symbols_map,
                symbol_order,
                ExprSymbolInfo {
                    name: lbl_name,
                    kind,
                    offset: seg.current_offset,
                    segment_name: seg.name.clone(),
                    segment_para: seg_para,
                    size: sz,
                    elements: 1,
                    value: None,
                    line: pl.line_num,
                    format_hint: VarFormatHint::Default,
                },
            );
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        if cursor >= tokens.len() {
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        // 10. Data definition (`[varName] DB|DW|DD|DQ|DT ...` or `varName: DB|DW|...`)
        let mut data_var_name: Option<String> = None;
        let mut from_colon_label = false;
        if tokens[cursor].kind == TokenKind::Ident
            && data_directive_size(&tokens[cursor].upper).is_none()
            && cursor + 1 < tokens.len()
            && tokens[cursor + 1].kind == TokenKind::Ident
            && data_directive_size(&tokens[cursor + 1].upper).is_some()
        {
            data_var_name = Some(tokens[cursor].upper.clone());
            cursor += 1;
        } else if data_directive_size(&tokens[cursor].upper).is_some() {
            if let Some(lbl) = last_colon_label.take() {
                data_var_name = Some(lbl);
                from_colon_label = true;
            }
        }

        if tokens[cursor].kind == TokenKind::Ident {
            if let Some(elem_size) = data_directive_size(&tokens[cursor].upper) {
                let data_tokens = &tokens[cursor + 1..];
                let format_hint = infer_data_format_hint(data_tokens, elem_size);
                let (var_offset, seg_name, seg_para, expanded) = {
                    let seg = &segments_map[&active_seg_key];
                    let ctx = ExprContext {
                        current_offset: seg.current_offset,
                        current_segment_name: &seg.name,
                        current_segment_para: seg.para_offset,
                        symbols: symbols_map,
                    };
                    let exp = expand_dup_tokens(data_tokens, elem_size, &ctx, is_pass1);
                    let sp = symbols_map
                        .get(&seg.name)
                        .map(|s| s.segment_para)
                        .unwrap_or(seg.para_offset);
                    (seg.current_offset, seg.name.clone(), sp, exp)
                };
                if let Some(ref err_msg) = expanded.error {
                    if !is_pass1 {
                        pass_errors.push(AssemblerError {
                            line: pl.line_num,
                            column: None,
                            message: err_msg.clone(),
                            severity: "error".to_string(),
                        });
                    }
                }
                if let Some(vname) = data_var_name {
                    if !from_colon_label {
                        record_symbol_decl(
                            &mut declared_in_pass,
                            &mut pass_errors,
                            is_pass1,
                            pl.line_num,
                            &vname,
                        );
                    }
                    register_symbol(
                        symbols_map,
                        symbol_order,
                        ExprSymbolInfo {
                            name: vname,
                            kind: SymbolKind::Var,
                            offset: var_offset,
                            segment_name: seg_name,
                            segment_para: seg_para,
                            size: elem_size,
                            elements: expanded.count,
                            value: None,
                            line: pl.line_num,
                            format_hint,
                        },
                    );
                }

                {
                    let seg = segments_map.get_mut(&active_seg_key).unwrap();
                    seg.bytes.extend_from_slice(&expanded.bytes);
                    seg.current_offset = seg.current_offset.wrapping_add(expanded.bytes.len() as u16);
                }
                emitted_bytes.extend_from_slice(&expanded.bytes);
                if prev_line_sizes[li] != -1 && prev_line_sizes[li] != emitted_bytes.len() as isize
                {
                    size_changed = true;
                }
                prev_line_sizes[li] = emitted_bytes.len() as isize;
                record_listing(&mut listing, &segments_map[&active_seg_key], &emitted_bytes);
                continue;
            }
        }

        // 11. Instruction prefixes: `cs:` / `es:` / `ss:` / `ds:` / `REP` / `LOCK`
        let mut prefix_bytes: Vec<u8> = Vec::new();
        while cursor < tokens.len() {
            let cur_tok = &tokens[cursor];
            if cur_tok.kind == TokenKind::Ident
                && matches!(cur_tok.upper.as_str(), "ES" | "CS" | "SS" | "DS")
                && cursor + 1 < tokens.len()
                && tokens[cursor + 1].kind == TokenKind::Colon
            {
                if let Some(pb) = prefix_byte(&cur_tok.upper) {
                    prefix_bytes.push(pb);
                }
                cursor += 2;
                continue;
            }
            if cur_tok.kind == TokenKind::Ident
                && matches!(
                    cur_tok.upper.as_str(),
                    "REP" | "REPE" | "REPZ" | "REPNE" | "REPNZ" | "LOCK"
                )
                && cursor + 1 < tokens.len()
            {
                if let Some(pb) = prefix_byte(&cur_tok.upper) {
                    prefix_bytes.push(pb);
                }
                cursor += 1;
                continue;
            }
            break;
        }

        if cursor >= tokens.len() {
            {
                let seg = segments_map.get_mut(&active_seg_key).unwrap();
                seg.bytes.extend_from_slice(&prefix_bytes);
                seg.current_offset = seg.current_offset.wrapping_add(prefix_bytes.len() as u16);
            }
            emitted_bytes.extend_from_slice(&prefix_bytes);
            record_listing(&mut listing, &segments_map[&active_seg_key], &emitted_bytes);
            continue;
        }

        // 12. Regular Instruction
        let mnem_tok = &tokens[cursor];
        if mnem_tok.kind != TokenKind::Ident {
            if !is_pass1 {
                pass_errors.push(AssemblerError {
                    line: pl.line_num,
                    column: None,
                    message: format!("Unexpected token '{}'", mnem_tok.text),
                    severity: "error".to_string(),
                });
            }
            record_listing(&mut listing, &segments_map[&active_seg_key], &[]);
            continue;
        }

        let operand_groups = split_top_level_commas(&tokens[cursor + 1..]);

        let enc = {
            let seg = &segments_map[&active_seg_key];
            let ctx = ExprContext {
                current_offset: seg.current_offset,
                current_segment_name: &seg.name,
                current_segment_para: seg.para_offset,
                symbols: symbols_map,
            };
            encode_instruction(
                &mnem_tok.upper,
                &operand_groups,
                &ctx,
                &EncodeOptions {
                    current_offset: seg.current_offset.wrapping_add(prefix_bytes.len() as u16),
                    is_pass1,
                    force_wide_jump: line_states[li].wide_jump,
                    in_far_proc,
                    is_com: format == OutputFormat::Com,
                },
            )
        };

        if let Some(ref err_msg) = enc.error {
            if !is_pass1 {
                pass_errors.push(AssemblerError {
                    line: pl.line_num,
                    column: None,
                    message: err_msg.clone(),
                    severity: "error".to_string(),
                });
            }
        }

        // Track if Jcc, LOOPcc, JCXZ, or JMP widened in pass 2+ so subsequent pass keeps monotonic size
        if !is_pass1
            && ((mnem_tok.upper == "JMP" && enc.bytes.len() == 3)
                || (enc.bytes.len() == 5 && enc.bytes[1] == 0x03 && enc.bytes[2] == 0xe9)
                || (mnem_tok.upper == "LOOP" && enc.bytes.len() == 6)
                || (mnem_tok.upper == "JCXZ" && enc.bytes.len() == 7))
        {
            line_states[li].wide_jump = true;
        }

        let mut full_bytes = Vec::with_capacity(prefix_bytes.len() + enc.bytes.len());
        full_bytes.extend_from_slice(&prefix_bytes);
        full_bytes.extend_from_slice(&enc.bytes);

        {
            let seg = segments_map.get_mut(&active_seg_key).unwrap();
            for rel_off in &enc.reloc_byte_offsets {
                relocations.push(PassReloc {
                    seg_name: seg.name.clone(),
                    offset: seg
                        .current_offset
                        .wrapping_add((prefix_bytes.len() + *rel_off) as u16),
                });
            }
            seg.bytes.extend_from_slice(&full_bytes);
            seg.current_offset = seg.current_offset.wrapping_add(full_bytes.len() as u16);
        }
        emitted_bytes.extend_from_slice(&full_bytes);

        if prev_line_sizes[li] != -1 && prev_line_sizes[li] != emitted_bytes.len() as isize {
            size_changed = true;
        }
        prev_line_sizes[li] = emitted_bytes.len() as isize;

        record_listing(&mut listing, &segments_map[&active_seg_key], &emitted_bytes);
    }

    // Update segment paragraph offsets for next pass
    let mut seg_list: Vec<SegmentState> = segment_order
        .iter()
        .filter_map(|k| segments_map.remove(k))
        .collect();

    if format == OutputFormat::Exe {
        let mut cur_para: u16 = 0;
        for seg in &mut seg_list {
            seg.para_offset = cur_para;
            if let Some(sym) = symbols_map.get_mut(&seg.name) {
                if sym.kind == SymbolKind::Segment {
                    if sym.segment_para != cur_para {
                        size_changed = true;
                    }
                    sym.segment_para = cur_para;
                }
            }
            let paras = seg.bytes.len().div_ceil(16) as u16;
            cur_para = cur_para.wrapping_add(paras);
        }
    } else {
        let base_seg = load_segment_directive.unwrap_or(if format == OutputFormat::Boot {
            0x0000
        } else {
            0x0100
        });
        for seg in &mut seg_list {
            seg.para_offset = base_seg;
        }
    }

    // Resolve entry point
    let mut entry_seg_name = seg_list
        .first()
        .map(|s| s.name.clone())
        .unwrap_or_else(|| "(NOSEG)".to_string());
    let mut entry_offset = seg_list.first().map(|s| s.base_org).unwrap_or(0);

    if let Some(ref lbl) = entry_label {
        if let Some(esym) = symbols_map.get(lbl) {
            entry_seg_name = esym.segment_name.clone();
            entry_offset = esym.offset;
        }
    } else if format == OutputFormat::Exe {
        let code_seg = seg_list
            .iter()
            .find(|s| s.name == "CODE")
            .or_else(|| seg_list.iter().find(|s| !s.is_stack && !s.bytes.is_empty()))
            .or_else(|| seg_list.first());
        if let Some(cs) = code_seg {
            entry_seg_name = cs.name.clone();
            entry_offset = cs.base_org;
        }
    }

    PassOutput {
        segments: seg_list,
        relocations,
        listing,
        entry_seg_name,
        entry_offset,
        first_user_org,
        size_changed,
        pass_errors,
    }
}

pub fn assemble(source: &str) -> AssemblerResult {
    let prep = preprocess(source);
    let mut errors: Vec<AssemblerError> = prep
        .errors
        .iter()
        .map(|e| AssemblerError {
            line: e.line,
            column: None,
            message: e.message.clone(),
            severity: e.severity.clone(),
        })
        .collect();

    let mut symbols_map: HashMap<String, ExprSymbolInfo> = HashMap::new();
    let mut symbol_order: Vec<String> = Vec::new();

    // Determine output format
    let mut has_multiple_or_named_segments = false;
    let mut has_stack_segment = false;
    let mut has_org_directive = false;
    for pl in &prep.lines {
        if pl.clean.is_empty() {
            continue;
        }
        let upper = pl.clean.to_ascii_uppercase();
        if is_exe_segment_directive(&upper) {
            has_multiple_or_named_segments = true;
            if contains_word_stack(&upper) {
                has_stack_segment = true;
            }
        }
        let trimmed = upper.trim_start();
        let org_cand = trimmed.strip_prefix('.').unwrap_or(trimmed);
        if org_cand == "ORG"
            || org_cand.starts_with("ORG ")
            || org_cand.starts_with("ORG\t")
        {
            has_org_directive = true;
        }
    }

    let format = match prep.directives.requested_format {
        Some(f) => f,
        None => {
            if has_multiple_or_named_segments || has_stack_segment {
                OutputFormat::Exe
            } else if has_org_directive {
                OutputFormat::Com
            } else {
                OutputFormat::Bin
            }
        }
    };

    let mut line_states: Vec<LineLayoutState> = (0..prep.lines.len())
        .map(|_| LineLayoutState { wide_jump: false })
        .collect();
    let mut prev_line_sizes: Vec<isize> = vec![-1; prep.lines.len()];

    // Run pass 1, then converge pass 2..N (up to 6 passes max)
    let _ = run_pass(
        true,
        format,
        &prep.lines,
        prep.directives.load_segment,
        &mut symbols_map,
        &mut symbol_order,
        &mut line_states,
        &mut prev_line_sizes,
    );
    let mut final_pass = run_pass(
        false,
        format,
        &prep.lines,
        prep.directives.load_segment,
        &mut symbols_map,
        &mut symbol_order,
        &mut line_states,
        &mut prev_line_sizes,
    );
    for _ in 0..5 {
        if !final_pass.size_changed {
            break;
        }
        final_pass = run_pass(
            false,
            format,
            &prep.lines,
            prep.directives.load_segment,
            &mut symbols_map,
            &mut symbol_order,
            &mut line_states,
            &mut prev_line_sizes,
        );
    }
    errors.extend(final_pass.pass_errors);

    let code_image: Vec<u8>;
    let binary: Vec<u8>;
    let load_segment: u16;
    let load_offset: u16;
    let initial_registers: RegisterState;
    let mut exe_relocs: Vec<ExeRelocation> = Vec::new();
    let mut binf: Option<BinfConfig> = None;

    if format == OutputFormat::Exe {
        // Concatenate paragraph-aligned segments
        let mut total_bytes: usize = 0;
        let seg_count = final_pass.segments.len();
        for (s, seg) in final_pass.segments.iter().enumerate() {
            let para_aligned_len = if s + 1 < seg_count {
                seg.bytes.len().div_ceil(16) * 16
            } else {
                seg.bytes.len()
            };
            total_bytes += para_aligned_len;
        }

        let mut img = vec![0u8; total_bytes];
        let mut cursor = 0usize;
        let mut seg_para_map: HashMap<String, u16> = HashMap::new();
        for (s, seg) in final_pass.segments.iter().enumerate() {
            seg_para_map.insert(seg.name.clone(), seg.para_offset);
            img[cursor..cursor + seg.bytes.len()].copy_from_slice(&seg.bytes);
            let para_aligned_len = if s + 1 < seg_count {
                seg.bytes.len().div_ceil(16) * 16
            } else {
                seg.bytes.len()
            };
            cursor += para_aligned_len;
        }
        code_image = img;

        for rel in &final_pass.relocations {
            exe_relocs.push(ExeRelocation {
                offset: rel.offset,
                segment: *seg_para_map.get(&rel.seg_name).unwrap_or(&0),
            });
        }

        // Build 512-byte MZ header
        let header_size: usize = 0x200;
        let total_file_size = header_size + code_image.len();
        let e_cblp = (total_file_size % 512) as u16;
        let e_cp = total_file_size.div_ceil(512) as u16;
        let stack_seg = final_pass.segments.iter().find(|s| s.is_stack);
        let e_ss = stack_seg.map(|s| s.para_offset).unwrap_or(0);
        let e_sp = stack_seg
            .map(|s| {
                if s.bytes.is_empty() {
                    0x0100
                } else {
                    (s.bytes.len() & 0xffff) as u16
                }
            })
            .unwrap_or(0); // no stack segment: emu8086.exe v4.08 writes SP = 0
        let e_cs = *seg_para_map.get(&final_pass.entry_seg_name).unwrap_or(&0);
        let e_ip = final_pass.entry_offset;

        let mut bin = vec![0u8; total_file_size];
        let write_u16 = |buf: &mut [u8], pos: usize, v: u16| {
            buf[pos] = (v & 0xff) as u8;
            buf[pos + 1] = (v >> 8) as u8;
        };

        bin[0] = 0x4d; // 'M'
        bin[1] = 0x5a; // 'Z'
        write_u16(&mut bin, 0x02, e_cblp);
        write_u16(&mut bin, 0x04, e_cp);
        write_u16(&mut bin, 0x06, exe_relocs.len() as u16);
        write_u16(&mut bin, 0x08, 0x0020); // 32 paragraphs = 512 bytes
        write_u16(&mut bin, 0x0a, 0x0000); // minalloc
        write_u16(&mut bin, 0x0c, 0xffff); // maxalloc
        write_u16(&mut bin, 0x0e, e_ss);
        write_u16(&mut bin, 0x10, e_sp);
        write_u16(&mut bin, 0x12, 0x0000); // checksum placeholder
        write_u16(&mut bin, 0x14, e_ip);
        write_u16(&mut bin, 0x16, e_cs);
        write_u16(&mut bin, 0x18, 0x001e); // lfarlc (0x1E in emu8086 v4.08)
        write_u16(&mut bin, 0x1a, 0x0000); // overlay
        write_u16(&mut bin, 0x1c, 0x0001); // reserved word hardcoded to 0x0001 by emu8086 v4.08

        for (i, rel) in exe_relocs.iter().enumerate() {
            if 0x1e + i * 4 + 3 >= header_size {
                break;
            }
            write_u16(&mut bin, 0x1e + i * 4, rel.offset);
            write_u16(&mut bin, 0x1e + i * 4 + 2, rel.segment);
        }

        bin[header_size..].copy_from_slice(&code_image);

        // Compute exact emu8086 MZ checksum: (0xFFFF - sum_u16_le) & 0xFFFF
        let mut sum16: u16 = 0;
        let mut idx = 0;
        while idx < bin.len() {
            let lo_b = bin[idx] as u16;
            let hi_b = if idx + 1 < bin.len() {
                bin[idx + 1] as u16
            } else {
                0
            };
            let w = lo_b | (hi_b << 8);
            sum16 = sum16.wrapping_add(w);
            idx += 2;
        }
        write_u16(&mut bin, 0x12, 0xffffu16.wrapping_sub(sum16));

        binary = bin;
        load_segment = 0x0710;
        load_offset = 0x0000;
        initial_registers = RegisterState {
            ax: 0,
            bx: 0,
            cx: 0,
            dx: 0,
            sp: e_sp,
            bp: 0,
            si: 0,
            di: 0,
            cs: load_segment.wrapping_add(e_cs),
            ds: load_segment.wrapping_sub(0x10),
            es: load_segment.wrapping_sub(0x10),
            ss: load_segment.wrapping_add(e_ss),
            ip: e_ip,
            flags: 0x0202,
        };
    } else {
        // COM / BIN / BOOT single-image formats
        let seg_bytes = final_pass
            .segments
            .first()
            .map(|s| s.bytes.clone())
            .unwrap_or_default();
        code_image = seg_bytes.clone();
        binary = seg_bytes;

        let regs = &prep.directives.registers;
        match format {
            OutputFormat::Com => {
                let org = final_pass.first_user_org.unwrap_or(0x0100);
                load_segment = prep.directives.load_segment.unwrap_or(0x0700);
                load_offset = org;
                initial_registers = RegisterState {
                    ax: 0,
                    bx: 0,
                    cx: 0,
                    dx: 0,
                    sp: 0xfffe,
                    bp: 0,
                    si: 0,
                    di: 0,
                    cs: load_segment,
                    ds: load_segment,
                    es: load_segment,
                    ss: load_segment,
                    ip: load_offset,
                    flags: 0x0202,
                };
            }
            OutputFormat::Boot => {
                let org = final_pass.first_user_org.unwrap_or(0x7c00);
                load_segment = prep.directives.load_segment.unwrap_or(0x0000);
                load_offset = prep.directives.load_offset.unwrap_or(org);
                initial_registers = RegisterState {
                    ax: regs.ax.unwrap_or(0),
                    bx: regs.bx.unwrap_or(0),
                    cx: regs.cx.unwrap_or(0),
                    dx: regs.dx.unwrap_or(0),
                    sp: regs.sp.unwrap_or(0xfffe),
                    bp: regs.bp.unwrap_or(0),
                    si: regs.si.unwrap_or(0),
                    di: regs.di.unwrap_or(0),
                    cs: regs.cs.unwrap_or(load_segment),
                    ds: regs.ds.unwrap_or(load_segment),
                    es: regs.es.unwrap_or(load_segment),
                    ss: regs.ss.unwrap_or(load_segment),
                    ip: regs.ip.unwrap_or(load_offset),
                    flags: 0x0202,
                };
                binf = Some(BinfConfig {
                    load_segment,
                    load_offset,
                    registers: initial_registers,
                    mem_patches: prep.directives.mem_patches.clone(),
                });
            }
            OutputFormat::Bin => {
                let org = final_pass.first_user_org.unwrap_or(0x0000);
                load_segment = prep.directives.load_segment.unwrap_or(0x0500);
                load_offset = prep.directives.load_offset.unwrap_or(org);
                initial_registers = RegisterState {
                    ax: regs.ax.unwrap_or(0),
                    bx: regs.bx.unwrap_or(0),
                    cx: regs.cx.unwrap_or(0),
                    dx: regs.dx.unwrap_or(0),
                    sp: regs.sp.unwrap_or(0xfffe),
                    bp: regs.bp.unwrap_or(0),
                    si: regs.si.unwrap_or(0),
                    di: regs.di.unwrap_or(0),
                    cs: regs.cs.unwrap_or(load_segment),
                    ds: regs.ds.unwrap_or(load_segment),
                    es: regs.es.unwrap_or(load_segment),
                    ss: regs.ss.unwrap_or(load_segment),
                    ip: regs.ip.unwrap_or(load_offset),
                    flags: 0x0202,
                };
                binf = Some(BinfConfig {
                    load_segment,
                    load_offset,
                    registers: initial_registers,
                    mem_patches: prep.directives.mem_patches.clone(),
                });
            }
            OutputFormat::Exe => unreachable!(),
        }
    }

    // Recompute exact physical addresses in listing and symbols based on load_segment
    let mut line_to_addr: HashMap<usize, u32> = HashMap::new();
    let mut addr_to_line: HashMap<u32, usize> = HashMap::new();

    for entry in &mut final_pass.listing {
        let runtime_seg = if format == OutputFormat::Exe {
            load_segment.wrapping_add(entry.segment)
        } else {
            load_segment
        };
        entry.segment = runtime_seg;
        entry.phys_addr = phys_addr(runtime_seg, entry.offset) as u32;
        if !entry.bytes.is_empty() && entry.line > 0 {
            line_to_addr.entry(entry.line).or_insert(entry.phys_addr);
            addr_to_line.entry(entry.phys_addr).or_insert(entry.line);
        }
    }

    let mut symbols: Vec<SymbolEntry> = Vec::with_capacity(symbol_order.len());
    for key in &symbol_order {
        if let Some(s) = symbols_map.get(key) {
            let runtime_seg = if format == OutputFormat::Exe {
                load_segment.wrapping_add(s.segment_para)
            } else {
                load_segment
            };
            symbols.push(SymbolEntry {
                name: s.name.clone(),
                segment: if s.kind == SymbolKind::Segment {
                    s.segment_para
                } else {
                    runtime_seg
                },
                segment_name: s.segment_name.clone(),
                offset: s.offset,
                phys_addr: phys_addr(runtime_seg, s.offset) as u32,
                size: s.size,
                elements: s.elements,
                kind: s.kind.as_str().to_string(),
                value: s.value,
                line: s.line,
                format_hint: s.format_hint,
            });
        }
    }

    let has_errors = errors.iter().any(|e| e.severity == "error");
    let listing_text = format_listing_text(
        &final_pass.listing,
        prep.directives.program_name.as_deref(),
        format,
        &binary,
        &exe_relocs,
    );
    let symbol_text = format_symbol_text(
        &symbols,
        prep.directives.program_name.as_deref(),
        format,
    );

    AssemblerResult {
        ok: !has_errors,
        format,
        binary,
        code_image,
        load_segment,
        load_offset,
        initial_registers,
        relocations: exe_relocs,
        binf,
        symbols,
        listing: final_pass.listing,
        line_to_addr,
        addr_to_line,
        start_devices: prep.directives.start_devices,
        errors,
        listing_text,
        symbol_text,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    fn to_hex_bytes(arr: &[u8]) -> String {
        arr.iter()
            .map(|b| format!("{:02X}", b))
            .collect::<Vec<_>>()
            .join(" ")
    }

    #[test]
    fn com_76_byte_suite_bit_for_bit_emu8086_v408() {
        let src = r#"org 100h
    mov ax, 1234h
    mov bl, 5
    mov cx, ax
    add al, 10
    add ax, 1000h
    add bx, 5
    add bx, 200
    add bx, -1
    sub cx, dx
    cmp al, 0
    xor dx, dx
    and si, 0ffh
    or di, 1
    inc ax
    dec bx
    inc cl
    xchg ax, bx
    xchg bx, cx
    lea dx, msg
    lea si, [bx+di+4]
    shl al, 4
    ror bx, 2
    push 1234h
    push ax
    pop cx
    int 3
    int 21h
    ret
msg db "Hi!$", 0
num dw 1234h
"#;
        let golden_hex = [
            "B8 34 12",
            "B3 05",
            "8B C8",
            "04 0A",
            "05 00 10",
            "83 C3 05",
            "81 C3 C8 00",
            "83 C3 FF",
            "2B CA",
            "3C 00",
            "33 D2",
            "81 E6 FF 00",
            "83 CF 01",
            "40",
            "4B",
            "FE C1",
            "93",
            "87 D9",
            "BA 45 01",
            "8D 71 04",
            "D0 E0 D0 E0 D0 E0 D0 E0",
            "D1 CB D1 CB",
            "68 34 12",
            "50",
            "59",
            "CC",
            "CD 21",
            "C3",
            "48 69 21 24 00",
            "34 12",
        ]
        .join(" ");

        let res = assemble(src);
        assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
        assert!(res.ok);
        assert_eq!(res.format, OutputFormat::Com);
        assert_eq!(res.binary.len(), 76);
        assert_eq!(to_hex_bytes(&res.binary), golden_hex);
    }

    #[test]
    fn addressing_modes_233_byte_suite_bit_for_bit_emu8086_v408() {
        let src = r#"org 100h
top:
    mov al, [bx]
    mov al, [bx+si]
    mov ax, [bp]
    mov ax, [bp+4]
    mov [di+100h], cx
    mov byte ptr [bx], 5
    mov word ptr [si], 1234h
    mov b.[bx], 7
    mov w.[di], 5
    mov es:[di], al
    cs: mov al, [si]
    push offset top
    push offset far_var
    call sub1
    jz top
    jne fwd
    loop top
    jcxz fwd
    rep movsb
    repe cmpsb
    repne scasb
    mul bl
    imul bx
    div cx
    idiv byte ptr [bx]
    neg ax
    not bl
    test al, 80h
    test bx, 0ffh
    in al, 7
    in ax, dx
    out 199, ax
    out dx, al
    pusha
    popa
    xlatb
    ret
sub1 proc near
    ret 2
sub1 endp
fwd:
    jmp short top
    jmp top
    db 140 dup(90h)
far_var db 42
"#;
        let expected_first_77 = [
            "8A 07",
            "8A 00",
            "8B 46 00",
            "8B 46 04",
            "89 8D 00 01",
            "C6 07 05",
            "C7 04 34 12",
            "C6 07 07",
            "C7 05 05 00",
            "26 88 05",
            "2E 8A 04",
            "68 00 01",
            "68 E8 01",
            "E8 2A 00",
            "74 D3",
            "75 29",
            "E2 CF",
            "E3 25",
            "F3 A4",
            "F3 A6",
            "F2 AE",
            "F6 E3",
            "F7 EB",
            "F7 F1",
            "F6 3F",
            "F7 D8",
            "F6 D3",
            "A8 80",
            "F7 C3 FF 00",
            "E4 07",
        ]
        .join(" ");

        let res = assemble(src);
        assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
        assert!(res.ok);
        assert_eq!(res.binary.len(), 233);
        assert_eq!(to_hex_bytes(&res.binary[..77]), expected_first_77);
    }

    #[test]
    fn hi_world_com_97_bytes_and_test_seg_exe_800_bytes_mz_checksum() {
        // Standalone test_seg.exe_ parity check (always runs even without Bottles installed)
        let test_seg_src = r#"#MAKE_EXE#
NAME "test_seg"
DATA SEGMENT
msg DB 'Hi$'
val DW 1234h
DATA ENDS
STACK SEGMENT STACK
DW 128 DUP(?)
STACK ENDS
CODE SEGMENT
ASSUME CS:CODE, DS:DATA, SS:STACK
START:
MOV AX, DATA
MOV DS, AX
MOV DX, OFFSET msg
MOV AH, 09h
INT 21h
MOV AH, 4Ch
INT 21h
CODE ENDS
END START
"#;
        let seg_res = assemble(test_seg_src);
        assert!(seg_res.errors.is_empty(), "errors: {:?}", seg_res.errors);
        assert!(seg_res.ok);
        assert_eq!(seg_res.format, OutputFormat::Exe);
        assert_eq!(seg_res.binary.len(), 800);
        assert_eq!(&seg_res.binary[0..2], b"MZ");
        // Verify exact emu8086 v4.08 checksum (0x221D) and header fields
        let csum = u16::from_le_bytes([seg_res.binary[0x12], seg_res.binary[0x13]]);
        assert_eq!(csum, 0x221D);
        assert_eq!(
            u16::from_le_bytes([seg_res.binary[0x18], seg_res.binary[0x19]]),
            0x001E
        );
        assert_eq!(
            u16::from_le_bytes([seg_res.binary[0x1C], seg_res.binary[0x1D]]),
            0x0001
        );
        assert_eq!(seg_res.relocations.len(), 1);
        assert_eq!(seg_res.relocations[0].segment, 0x0011);
        assert_eq!(seg_res.relocations[0].offset, 0x0001);

        // Verify against real Bottles emu8086.exe MyBuild binaries when present on disk
        let dir = Path::new(
            "/home/emir/.var/app/com.usebottles.bottles/data/bottles/bottles/Emu8086/drive_c/emu8086/MyBuild",
        );
        if dir.join("hi-world.com_").exists() {
            for (asm_name, bin_name, expected_len) in [
                ("hi-world.com_.~asm", "hi-world.com_", 97usize),
                ("test_seg.exe_.~asm", "test_seg.exe_", 800usize),
            ] {
                let src = std::fs::read_to_string(dir.join(asm_name)).expect("read asm");
                let real_bin = std::fs::read(dir.join(bin_name)).expect("read real bin");
                assert_eq!(real_bin.len(), expected_len);
                let res = assemble(&src);
                assert!(
                    res.ok && res.errors.is_empty(),
                    "{} errors: {:?}",
                    asm_name,
                    res.errors
                );
                assert_eq!(
                    res.binary.len(),
                    real_bin.len(),
                    "{} length mismatch",
                    bin_name
                );
                assert_eq!(
                    to_hex_bytes(&res.binary),
                    to_hex_bytes(&real_bin),
                    "{} byte mismatch against real emu8086.exe v4.08",
                    bin_name
                );
            }
        }
    }

    #[test]
    fn emu8086_inc_macros_and_define_procs_assemble_cleanly() {
        let src = r#"include 'emu8086.inc'
org 100h
    PRINTN 'Enter number:'
    CALL SCAN_NUM
    MOV AX, CX
    CALL PRINT_NUM
    PUTC '!'
    RET
DEFINE_SCAN_NUM
DEFINE_PRINT_NUM
DEFINE_PRINT_NUM_UNS
END
"#;
        let res = assemble(src);
        assert!(res.errors.is_empty(), "errors: {:?}", res.errors);
        assert!(res.ok);
        assert_eq!(res.format, OutputFormat::Com);
        assert!(res.binary.len() > 150);
    }

    #[test]
    fn bracketless_var_plus_register_addressing_matches_bracketed_encoding() {
        let bracketless = r#"org 100h
mov cx, 5
mov si, 4
mov di, 0
dongu:
mov al ,sayilar+si
cbw
mov genis+di, ax
inc di
inc di
dec si
loop dongu
mov cx, 5
mov si, 8
mov di, 0
mov ax, genis+si
dongu2:
mov kumulatif+di , ax
dec si
dec si
inc di
inc di
add ax, genis+si
loop dongu2
ret
sayilar db  100, 90, -120, 110, -70
genis dw ?, ?, ?, ?, ?
kumulatif dw ?, ?, ?, ?, ?
"#;
        let bracketed = r#"org 100h
mov cx, 5
mov si, 4
mov di, 0
dongu:
mov al ,[sayilar+si]
cbw
mov [genis+di], ax
inc di
inc di
dec si
loop dongu
mov cx, 5
mov si, 8
mov di, 0
mov ax, [genis+si]
dongu2:
mov [kumulatif+di] , ax
dec si
dec si
inc di
inc di
add ax, [genis+si]
loop dongu2
ret
sayilar db  100, 90, -120, 110, -70
genis dw ?, ?, ?, ?, ?
kumulatif dw ?, ?, ?, ?, ?
"#;
        let res1 = assemble(bracketless);
        let res2 = assemble(bracketed);
        assert!(res1.ok && res1.errors.is_empty(), "errors: {:?}", res1.errors);
        assert!(res2.ok && res2.errors.is_empty(), "errors: {:?}", res2.errors);
        assert_eq!(res1.binary, res2.binary);

        let mixed = r#"org 100h
mov al, si+arr
mov al, arr+[si]
mov al, [arr]+si
mov ax, warr+bx+si+2
ret
arr db 1, 2
warr dw 10, 20
"#;
        let mixed_expected = r#"org 100h
mov al, [arr+si]
mov al, [arr+si]
mov al, [arr+si]
mov ax, [warr+bx+si+2]
ret
arr db 1, 2
warr dw 10, 20
"#;
        let m1 = assemble(mixed);
        let m2 = assemble(mixed_expected);
        assert!(m1.ok && m1.errors.is_empty(), "errors: {:?}", m1.errors);
        assert_eq!(m1.binary, m2.binary);
    }

    #[test]
    fn dot_org_cpu_mode_and_listing_directives_assemble_cleanly() {
        let src = r#"title My Program
page 60, 132
subttl Section 1
.8086
.org 100h
mov byte [bx], 5
mov word [si], 1234h
ret
"#;
        let expected = r#"org 100h
mov byte ptr [bx], 5
mov word ptr [si], 1234h
ret
"#;
        let r1 = assemble(src);
        let r2 = assemble(expected);
        assert!(r1.ok && r1.errors.is_empty(), "errors: {:?}", r1.errors);
        assert_eq!(r1.binary, r2.binary);
    }

    #[test]
    fn colon_data_dq_dt_com_without_org_and_format_hints() {
        let src = r#"#MAKE_COM#
mov ax, x
hlt
arr: db 1, 2, 3
x dw 51827
msg db "hello"
ch db 'A'
neg_v dw -5
hx_v dw 0ABCDh
bn_v db 1010b
q_v dq 0123456789ABCDEFh
t_v dt 1234h
K EQU 42
"#;
        let res = assemble(src);
        assert!(res.ok && res.errors.is_empty(), "errors: {:?}", res.errors);
        assert_eq!(res.format, OutputFormat::Com);
        assert_eq!(res.load_offset, 0x0100);

        let find_sym = |n: &str| res.symbols.iter().find(|s| s.name == n).unwrap();

        let arr = find_sym("ARR");
        assert_eq!(arr.kind, "var");
        assert_eq!(arr.size, 1);
        assert_eq!(arr.elements, 3);

        let x = find_sym("X");
        assert!(x.offset >= 0x0100);
        // MOV AX, [x] encoding is A1 lo hi; verify it matches x.offset
        assert_eq!(res.binary[0], 0xA1);
        assert_eq!(u16::from_le_bytes([res.binary[1], res.binary[2]]), x.offset);
        assert_eq!(x.format_hint, VarFormatHint::Unsigned);

        assert_eq!(find_sym("MSG").format_hint, VarFormatHint::String);
        assert_eq!(find_sym("CH").format_hint, VarFormatHint::Ascii);
        assert_eq!(find_sym("NEG_V").format_hint, VarFormatHint::Signed);
        assert_eq!(find_sym("HX_V").format_hint, VarFormatHint::Hex);
        assert_eq!(find_sym("BN_V").format_hint, VarFormatHint::Bin);

        let q = find_sym("Q_V");
        assert_eq!(q.size, 8);
        assert_eq!(q.elements, 1);
        let q_idx = (q.offset - 0x0100) as usize;
        assert_eq!(
            &res.binary[q_idx..q_idx + 8],
            &0x0123_4567_89AB_CDEFu64.to_le_bytes()
        );

        let t = find_sym("T_V");
        assert_eq!(t.size, 10);
        assert_eq!(t.elements, 1);
        let t_idx = (t.offset - 0x0100) as usize;
        assert_eq!(&res.binary[t_idx..t_idx + 10], &[0x34, 0x12, 0, 0, 0, 0, 0, 0, 0, 0]);

        let k = find_sym("K");
        assert_eq!(k.kind, "equ");
        assert_eq!(k.value, Some(42));

        // Plain source without #MAKE_COM# or ORG defaults to BIN at offset 0x0000 (matching real emu8086.exe)
        let bin_res = assemble("mov ax, x\nhlt\nx dw 5\n");
        assert!(bin_res.ok && bin_res.errors.is_empty());
        assert_eq!(bin_res.format, OutputFormat::Bin);
        assert_eq!(bin_res.load_offset, 0x0000);
        let bx = bin_res.symbols.iter().find(|s| s.name == "X").unwrap();
        assert_eq!(bx.offset, 4);
        assert_eq!(&bin_res.binary[0..3], &[0xA1, 0x04, 0x00]);
    }

    /// Expected bytes come from emu8086.exe v4.08 listings.
    #[test]
    fn far_loop_targets_expand_like_emu8086() {
        for (op, fwd, back) in [
            ("loop", &[0x49, 0xE3, 0x03, 0xE9, 0x80, 0x00][..], &[0x49, 0xE3, 0x03, 0xE9, 0x7B, 0xFF][..]),
            ("loopz", &[0xE0, 0x03, 0xE9, 0x80, 0x00], &[0xE0, 0x03, 0xE9, 0x7C, 0xFF]),
            ("loopnz", &[0xE1, 0x03, 0xE9, 0x80, 0x00], &[0xE1, 0x03, 0xE9, 0x7C, 0xFF]),
            ("jcxz", &[0x0B, 0xC9, 0x75, 0x03, 0xE9, 0x80, 0x00], &[0x0B, 0xC9, 0x75, 0x03, 0xE9, 0x7A, 0xFF]),
        ] {
            let r = assemble(&format!("org 100h\n{op} ileri\ndb 128 dup(90h)\nileri: ret\n"));
            assert!(r.ok, "{op}: {:?}", r.errors);
            assert_eq!(&r.binary[..fwd.len()], fwd, "{op} forward");
            let r = assemble(&format!("org 100h\nbas:\ndb 127 dup(90h)\n{op} bas\nret\n"));
            assert!(r.ok, "{op}: {:?}", r.errors);
            assert_eq!(&r.binary[127..127 + back.len()], back, "{op} backward");
        }
        let r = assemble("org 100h\nbas:\ndb 126 dup(90h)\nloop bas\nret\n");
        assert_eq!(&r.binary[126..128], &[0xE2, 0x80]);
    }

    /// Expected bytes come from emu8086.exe v4.08.
    #[test]
    fn com_segment_values_use_cs_and_dot_stack_is_filled_with_t() {
        for (src, want) in [
            ("mov ax, seg x", &[0x8C, 0xC8][..]),
            ("mov bx, seg x", &[0x8C, 0xCB]),
            ("mov dx, seg x", &[0x8C, 0xCA]),
            ("mov ax, @data", &[0x8C, 0xC8]),
            ("mov w, seg x", &[0x8C, 0x0E, 0x06, 0x01]),
        ] {
            let r = assemble(&format!("org 100h\n{src}\nret\nx db 1\nw dw 0\n"));
            assert!(r.ok, "{src}: {:?}", r.errors);
            assert_eq!(&r.binary[..want.len()], want, "{src}");
        }

        let r = assemble(".model small\n.stack 11h\n.data\nx db 1\n.code\nmov ax, @data\nint 20h\nend\n");
        assert!(r.ok, "{:?}", r.errors);
        assert_eq!(&r.code_image[..0x11], &[b'T'; 0x11]);
        assert_eq!(&r.code_image[0x11..0x21], &[0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
        assert_eq!(&r.code_image[0x30..0x33], &[0xB8, 0x02, 0x00]);

        let r = assemble("stk segment stack\ndb 8 dup(?)\nstk ends\ncode segment\nint 20h\ncode ends\nend\n");
        assert_eq!(&r.code_image[..8], &[0; 8]);

        let r = assemble("code segment\nint 20h\ncode ends\nend\n");
        assert_eq!(&r.binary[0x10..0x12], &[0, 0]);
    }
}

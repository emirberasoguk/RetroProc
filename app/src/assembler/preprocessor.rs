use std::collections::HashMap;

use crate::types::{MemPatch, OutputFormat};

use super::emu8086_inc::EMU8086_INC_SOURCE;
use super::lexer::{is_ident_cont, is_ident_start, parse_number_literal, strip_comments};

#[derive(Debug, Clone)]
pub struct PreprocessedLine {
    pub line_num: usize,
    pub source: String,
    pub clean: String,
    pub from_include: bool,
    pub from_macro: bool,
}

#[derive(Debug, Clone, Default)]
pub struct PartialRegisters {
    pub ax: Option<u16>,
    pub bx: Option<u16>,
    pub cx: Option<u16>,
    pub dx: Option<u16>,
    pub sp: Option<u16>,
    pub bp: Option<u16>,
    pub si: Option<u16>,
    pub di: Option<u16>,
    pub cs: Option<u16>,
    pub ds: Option<u16>,
    pub es: Option<u16>,
    pub ss: Option<u16>,
    pub ip: Option<u16>,
}

#[derive(Debug, Clone, Default)]
pub struct DirectiveMetadata {
    pub requested_format: Option<OutputFormat>,
    pub load_segment: Option<u16>,
    pub load_offset: Option<u16>,
    pub registers: PartialRegisters,
    pub mem_patches: Vec<MemPatch>,
    pub start_devices: Vec<String>,
    pub program_name: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PreprocessError {
    pub line: usize,
    pub message: String,
    pub severity: String,
}

#[derive(Debug, Clone)]
pub struct PreprocessResult {
    pub lines: Vec<PreprocessedLine>,
    pub directives: DirectiveMetadata,
    pub errors: Vec<PreprocessError>,
}

#[derive(Debug, Clone)]
struct MacroDef {
    name: String,
    params: Vec<String>,
    body: Vec<String>,
}

#[derive(Debug, Clone)]
struct RawLine {
    line_num: usize,
    raw: String,
    source_text: String,
    from_include: bool,
    from_macro: bool,
}

const DEVICE_NAME_MAP: &[(&str, &str)] = &[
    ("LED_DISPLAY.EXE", "led_display"),
    ("LED_DISPLAY", "led_display"),
    ("TRAFFIC_LIGHTS.EXE", "traffic_lights"),
    ("TRAFFIC_LIGHTS", "traffic_lights"),
    ("STEPPER_MOTOR.EXE", "stepper_motor"),
    ("STEPPER_MOTOR", "stepper_motor"),
    ("THERMOMETER.EXE", "thermometer"),
    ("THERMOMETER", "thermometer"),
    ("ROBOT.EXE", "robot"),
    ("ROBOT", "robot"),
    ("PRINTER.EXE", "printer"),
    ("PRINTER", "printer"),
    ("SIMPLE.EXE", "simple"),
    ("SIMPLE", "simple"),
    ("VGA_STATE.EXE", "vga_state"),
    ("VGA_STATE", "vga_state"),
];

fn lookup_device_id(upper_name: &str) -> Option<&'static str> {
    for &(k, v) in DEVICE_NAME_MAP {
        if k == upper_name {
            return Some(v);
        }
    }
    None
}

fn parse_hash_number(val: &str) -> Option<u16> {
    let trimmed = val.trim();
    if trimmed.is_empty() {
        return None;
    }
    parse_number_literal(trimmed, 16).map(|n| (n & 0xffff) as u16)
}

fn parse_addr_spec(spec: &str) -> Option<u32> {
    let s = spec.trim();
    if let Some(colon_idx) = s.find(':') {
        let seg = u32::from_str_radix(s[..colon_idx].trim(), 16).ok()?;
        let off = u32::from_str_radix(s[colon_idx + 1..].trim(), 16).ok()?;
        return Some((((seg & 0xffff) << 4) + (off & 0xffff)) & 0xf_ffff);
    }
    let phys = u32::from_str_radix(s, 16).ok()?;
    Some(phys & 0xf_ffff)
}

fn parse_mem_directive(raw: &str) -> Vec<MemPatch> {
    let mut patches = Vec::new();
    for entry in raw.split('-') {
        let Some(comma_idx) = entry.find(',') else {
            continue;
        };
        let addr_str = entry[..comma_idx].trim();
        let hex_str: String = entry[comma_idx + 1..]
            .chars()
            .filter(|c| !c.is_whitespace())
            .collect();
        let Some(phys) = parse_addr_spec(addr_str) else {
            continue;
        };
        if hex_str.len() < 2 {
            continue;
        }
        let mut bytes = Vec::new();
        let hex_bytes = hex_str.as_bytes();
        let mut i = 0;
        while i + 1 < hex_bytes.len() {
            if let Ok(pair) = std::str::from_utf8(&hex_bytes[i..i + 2]) {
                if let Ok(b) = u8::from_str_radix(pair, 16) {
                    bytes.push(b);
                }
            }
            i += 2;
        }
        if !bytes.is_empty() {
            patches.push(MemPatch {
                phys_addr: phys,
                bytes,
            });
        }
    }
    patches
}

fn extract_hash_directives(line: &str, meta: &mut DirectiveMetadata) -> String {
    let mut out = String::with_capacity(line.len());
    let mut rest = line;

    while let Some(start) = rest.find('#') {
        out.push_str(&rest[..start]);
        let after_start = &rest[start + 1..];
        // Find next '#', '\r', or '\n'
        let mut close_idx = None;
        for (idx, ch) in after_start.char_indices() {
            if ch == '#' {
                if idx > 0 {
                    close_idx = Some(idx);
                }
                break;
            }
            if ch == '\r' || ch == '\n' {
                break;
            }
        }

        if let Some(end) = close_idx {
            let inner = &after_start[..end];
            let t = inner.trim();
            let u = t.to_ascii_uppercase();
            if u == "MAKE_COM" {
                meta.requested_format = Some(OutputFormat::Com);
            } else if u == "MAKE_EXE" {
                meta.requested_format = Some(OutputFormat::Exe);
            } else if u == "MAKE_BIN" {
                meta.requested_format = Some(OutputFormat::Bin);
            } else if u == "MAKE_BOOT" {
                meta.requested_format = Some(OutputFormat::Boot);
            } else if u.starts_with("START=") {
                let raw_path = t[6..].trim().to_ascii_uppercase();
                let dev_raw = raw_path
                    .rsplit(['/', '\\'])
                    .next()
                    .unwrap_or(&raw_path);
                if let Some(dev_id) = lookup_device_id(dev_raw) {
                    if !meta.start_devices.iter().any(|d| d == dev_id) {
                        meta.start_devices.push(dev_id.to_string());
                    }
                }
            } else if u.starts_with("LOAD_SEGMENT=") {
                if let Some(v) = parse_hash_number(&t[13..]) {
                    meta.load_segment = Some(v);
                }
            } else if u.starts_with("LOAD_OFFSET=") {
                if let Some(v) = parse_hash_number(&t[12..]) {
                    meta.load_offset = Some(v);
                }
            } else if u.starts_with("MEM=") {
                meta.mem_patches.extend(parse_mem_directive(&t[4..]));
            } else if let Some(eq_idx) = u.find('=') {
                if eq_idx > 0 {
                    let reg_name = u[..eq_idx].trim().to_ascii_lowercase();
                    if let Some(val) = parse_hash_number(&t[eq_idx + 1..]) {
                        match reg_name.as_str() {
                            "ax" => meta.registers.ax = Some(val),
                            "bx" => meta.registers.bx = Some(val),
                            "cx" => meta.registers.cx = Some(val),
                            "dx" => meta.registers.dx = Some(val),
                            "sp" => meta.registers.sp = Some(val),
                            "bp" => meta.registers.bp = Some(val),
                            "si" => meta.registers.si = Some(val),
                            "di" => meta.registers.di = Some(val),
                            "cs" => meta.registers.cs = Some(val),
                            "ds" => meta.registers.ds = Some(val),
                            "es" => meta.registers.es = Some(val),
                            "ss" => meta.registers.ss = Some(val),
                            "ip" => meta.registers.ip = Some(val),
                            _ => {}
                        }
                    }
                }
            }
            rest = &after_start[end + 1..];
        } else {
            out.push('#');
            rest = after_start;
        }
    }

    out.push_str(rest);
    out
}

fn scan_device_mentions(raw_source: &str, meta: &mut DirectiveMetadata) {
    let upper = raw_source.to_ascii_uppercase();
    for &(exe_name, dev_id) in DEVICE_NAME_MAP {
        if exe_name.ends_with(".EXE") && upper.contains(exe_name) {
            if !meta.start_devices.iter().any(|d| d == dev_id) {
                meta.start_devices.push(dev_id.to_string());
            }
        }
    }
}

fn split_macro_args(arg_str: &str) -> Vec<String> {
    let mut args = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut depth: usize = 0;
    let chars: Vec<char> = arg_str.chars().collect();
    let mut i = 0;

    while i < chars.len() {
        let ch = chars[i];
        if let Some(q) = quote {
            cur.push(ch);
            if ch == q {
                if i + 1 < chars.len() && chars[i + 1] == q {
                    i += 1;
                    cur.push(chars[i]);
                } else {
                    quote = None;
                }
            }
            i += 1;
            continue;
        }
        if ch == '\'' || ch == '"' {
            quote = Some(ch);
            cur.push(ch);
        } else if ch == '(' || ch == '[' {
            depth += 1;
            cur.push(ch);
        } else if (ch == ')' || ch == ']') && depth > 0 {
            depth -= 1;
            cur.push(ch);
        } else if ch == ',' && depth == 0 {
            args.push(cur.trim().to_string());
            cur.clear();
        } else {
            cur.push(ch);
        }
        i += 1;
    }

    if !cur.trim().is_empty() || !args.is_empty() {
        args.push(cur.trim().to_string());
    }
    args
}

fn replace_identifiers_outside_strings(line: &str, replacements: &HashMap<String, String>) -> String {
    if replacements.is_empty() {
        return line.to_string();
    }
    let mut out = String::with_capacity(line.len());
    let chars: Vec<char> = line.chars().collect();
    let len = chars.len();
    let mut i = 0;

    while i < len {
        let ch = chars[i];
        if ch == '\'' || ch == '"' {
            let q = ch;
            out.push(ch);
            i += 1;
            while i < len {
                out.push(chars[i]);
                if chars[i] == q {
                    if i + 1 < len && chars[i + 1] == q {
                        out.push(chars[i + 1]);
                        i += 2;
                        continue;
                    }
                    i += 1;
                    break;
                }
                i += 1;
            }
            continue;
        }
        if ch == ';' {
            let rest: String = chars[i..].iter().collect();
            out.push_str(&rest);
            break;
        }
        if is_ident_start(ch) {
            let mut j = i + 1;
            while j < len && is_ident_cont(chars[j]) {
                j += 1;
            }
            let word: String = chars[i..j].iter().collect();
            let upper = word.to_ascii_uppercase();
            if let Some(rep) = replacements.get(&upper) {
                out.push_str(rep);
            } else {
                out.push_str(&word);
            }
            i = j;
            continue;
        }
        out.push(ch);
        i += 1;
    }
    out
}

/// Match `^COMMENT\s+(\S)(.*)$` (case-insensitive)
fn match_comment_directive(trimmed: &str) -> Option<(char, &str)> {
    if trimmed.len() < 8 {
        return None;
    }
    let prefix = trimmed.get(..7)?;
    if !prefix.eq_ignore_ascii_case("COMMENT") {
        return None;
    }
    let after = &trimmed[7..];
    let first_ws = after.chars().next()?;
    if !first_ws.is_whitespace() {
        return None;
    }
    let rest_trimmed = after.trim_start();
    let delim = rest_trimmed.chars().next()?;
    let rest = &rest_trimmed[delim.len_utf8()..];
    Some((delim, rest))
}

/// Match `^NAME\s+["']([^"']+)["']$` (case-insensitive)
fn match_name_directive(trimmed: &str) -> Option<String> {
    if trimmed.len() < 7 {
        return None;
    }
    let prefix = trimmed.get(..4)?;
    if !prefix.eq_ignore_ascii_case("NAME") {
        return None;
    }
    let after = &trimmed[4..];
    if !after.chars().next()?.is_whitespace() {
        return None;
    }
    let rest = after.trim_start();
    let first = rest.chars().next()?;
    let last = rest.chars().last()?;
    if (first == '"' || first == '\'') && (last == '"' || last == '\'') && rest.len() >= 3 {
        let inner = &rest[1..rest.len() - 1];
        if !inner.contains('"') && !inner.contains('\'') && !inner.is_empty() {
            return Some(inner.to_string());
        }
    }
    None
}

/// Match `^INCLUDE\s+['"]?([^'"]+)['"]?$` (case-insensitive)
fn match_include_directive(trimmed: &str) -> Option<String> {
    if trimmed.len() < 9 {
        return None;
    }
    let prefix = trimmed.get(..7)?;
    if !prefix.eq_ignore_ascii_case("INCLUDE") {
        return None;
    }
    let after = &trimmed[7..];
    if !after.chars().next()?.is_whitespace() {
        return None;
    }
    let mut rest = after.trim_start();
    if rest.starts_with('\'') || rest.starts_with('"') {
        rest = &rest[1..];
    }
    if rest.ends_with('\'') || rest.ends_with('"') {
        rest = &rest[..rest.len() - 1];
    }
    if rest.is_empty() || rest.contains('\'') || rest.contains('"') {
        return None;
    }
    Some(rest.to_string())
}

fn split_leading_ident(s: &str) -> Option<(&str, &str)> {
    let mut chars = s.char_indices();
    let (_, first) = chars.next()?;
    if !is_ident_start(first) {
        return None;
    }
    let mut end = first.len_utf8();
    for (idx, ch) in chars {
        if is_ident_cont(ch) {
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    Some((&s[..end], &s[end..]))
}

/// Match `^([A-Za-z_@?][A-Za-z0-9_@$?]*)\s+MACRO(?:\s+(.*))?$` (case-insensitive)
fn match_macro_def(clean: &str) -> Option<(String, Vec<String>)> {
    let (ident, rest) = split_leading_ident(clean)?;
    if rest.is_empty() || !rest.chars().next()?.is_whitespace() {
        return None;
    }
    let after_ws = rest.trim_start();
    if after_ws.len() < 5 {
        return None;
    }
    if !after_ws.get(..5)?.eq_ignore_ascii_case("MACRO") {
        return None;
    }
    let tail = &after_ws[5..];
    if tail.is_empty() {
        return Some((ident.to_ascii_uppercase(), Vec::new()));
    }
    if !tail.chars().next()?.is_whitespace() {
        return None;
    }
    let params_raw = tail.trim_start();
    let params = params_raw
        .split(',')
        .map(|p| p.trim().to_ascii_uppercase())
        .filter(|p| !p.is_empty())
        .collect();
    Some((ident.to_ascii_uppercase(), params))
}

/// Match `^[A-Za-z_@?][A-Za-z0-9_@$?]*\s+MACRO\b` (case-insensitive)
fn is_nested_macro_def(clean: &str) -> bool {
    let Some((_, rest)) = split_leading_ident(clean) else {
        return false;
    };
    if rest.is_empty() || !rest.chars().next().is_some_and(|c| c.is_whitespace()) {
        return false;
    }
    let after_ws = rest.trim_start();
    if after_ws.len() < 5 {
        return false;
    }
    if !after_ws.get(..5).is_some_and(|s| s.eq_ignore_ascii_case("MACRO")) {
        return false;
    }
    let tail = &after_ws[5..];
    tail.is_empty()
        || !tail
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Match `^(?:[A-Za-z_@?$][A-Za-z0-9_@$?]*\s+)?ENDM\b` (case-insensitive)
fn is_endm(clean: &str) -> bool {
    let mut s = clean;
    if !s.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("ENDM"))
        || s.get(4..5)
            .is_some_and(|c| c.chars().next().is_some_and(|ch| ch.is_ascii_alphanumeric() || ch == '_'))
    {
        // Check for `<macro_name> ENDM`
        let mut chars = s.char_indices();
        let Some((_, first)) = chars.next() else {
            return false;
        };
        if !(first.is_ascii_alphabetic() || matches!(first, '_' | '@' | '?' | '$')) {
            return false;
        }
        let mut end = first.len_utf8();
        for (idx, ch) in chars {
            if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '@' | '$' | '?') {
                end = idx + ch.len_utf8();
            } else {
                break;
            }
        }
        let rest = &s[end..];
        if !rest.chars().next().is_some_and(|c| c.is_whitespace()) {
            return false;
        }
        s = rest.trim_start();
    }
    if s.len() < 4 || !s.get(..4).is_some_and(|p| p.eq_ignore_ascii_case("ENDM")) {
        return false;
    }
    let tail = &s[4..];
    tail.is_empty()
        || !tail
            .chars()
            .next()
            .is_some_and(|c| c.is_ascii_alphanumeric() || c == '_')
}

/// Match `^([A-Za-z_@?][A-Za-z0-9_@$?]*\s*:)\s*(.*)$`
fn split_leading_label(clean: &str) -> Option<(&str, &str)> {
    let (ident, rest) = split_leading_ident(clean)?;
    let ws_trimmed = rest.trim_start();
    if !ws_trimmed.starts_with(':') {
        return None;
    }
    let colon_offset = clean.len() - ws_trimmed.len();
    let label_prefix = &clean[..colon_offset + 1];
    let _ = ident;
    let stmt = ws_trimmed[1..].trim();
    Some((label_prefix, stmt))
}

/// Match `^([A-Za-z_@?][A-Za-z0-9_@$?]*)(?:\s+(.*))?$`
fn match_macro_invocation(stmt: &str) -> Option<(&str, &str)> {
    let (ident, rest) = split_leading_ident(stmt)?;
    if rest.is_empty() {
        return Some((ident, ""));
    }
    if !rest.chars().next()?.is_whitespace() {
        return None;
    }
    Some((ident, rest.trim_start()))
}

/// Match `^LOCAL\s+(.*)$` (case-insensitive)
fn match_local_directive(clean: &str) -> Option<&str> {
    if clean.len() < 6 {
        return None;
    }
    if !clean.get(..5)?.eq_ignore_ascii_case("LOCAL") {
        return None;
    }
    let rest = &clean[5..];
    if !rest.chars().next()?.is_whitespace() {
        return None;
    }
    Some(rest.trim_start())
}

fn expand_lines(
    input_lines: &[RawLine],
    depth: usize,
    macros: &mut HashMap<String, MacroDef>,
    macro_counter: &mut usize,
    directives: &mut DirectiveMetadata,
    errors: &mut Vec<PreprocessError>,
) -> Vec<PreprocessedLine> {
    if depth > 32 {
        errors.push(PreprocessError {
            line: 1,
            message: "Macro expansion depth exceeded (possible recursion)".to_string(),
            severity: "error".to_string(),
        });
        return Vec::new();
    }

    let mut out = Vec::new();
    let mut i = 0;
    let mut local_comment_delim: Option<char> = None;

    while i < input_lines.len() {
        let item = &input_lines[i];
        let mut line_text = item.raw.clone();

        if let Some(delim) = local_comment_delim {
            if let Some(close_idx) = line_text.find(delim) {
                line_text = line_text[close_idx + delim.len_utf8()..].to_string();
                local_comment_delim = None;
            } else {
                out.push(PreprocessedLine {
                    line_num: item.line_num,
                    source: item.source_text.clone(),
                    clean: String::new(),
                    from_include: item.from_include,
                    from_macro: item.from_macro,
                });
                i += 1;
                continue;
            }
        }

        let without_hash = extract_hash_directives(&line_text, directives);
        let clean = strip_comments(&without_hash).trim().to_string();

        if let Some((delim, rest)) = match_comment_directive(&clean) {
            if !rest.contains(delim) {
                local_comment_delim = Some(delim);
            }
            out.push(PreprocessedLine {
                line_num: item.line_num,
                source: item.source_text.clone(),
                clean: String::new(),
                from_include: item.from_include,
                from_macro: item.from_macro,
            });
            i += 1;
            continue;
        }

        // Check MACRO definition: `NAME MACRO [p1, p2, ...]`
        if let Some((m_name, params)) = match_macro_def(&clean) {
            let mut body = Vec::new();
            let mut nesting: usize = 1;
            i += 1;
            while i < input_lines.len() && nesting > 0 {
                let b_clean = strip_comments(&input_lines[i].raw).trim();
                if is_nested_macro_def(b_clean) {
                    nesting += 1;
                } else if is_endm(b_clean) {
                    nesting -= 1;
                    if nesting == 0 {
                        i += 1;
                        break;
                    }
                }
                body.push(input_lines[i].raw.clone());
                i += 1;
            }
            macros.insert(
                m_name.clone(),
                MacroDef {
                    name: m_name,
                    params,
                    body,
                },
            );
            if !item.from_include && !item.from_macro {
                out.push(PreprocessedLine {
                    line_num: item.line_num,
                    source: item.source_text.clone(),
                    clean: String::new(),
                    from_include: false,
                    from_macro: false,
                });
            }
            continue;
        }

        // Check macro invocation (may have leading label `lbl: MACRO_NAME args`)
        let (label_prefix, stmt) = if let Some((lp, st)) = split_leading_label(&clean) {
            (Some(lp.to_string()), st.to_string())
        } else {
            (None, clean.clone())
        };

        if !stmt.is_empty() {
            if let Some((cand_raw, args_str)) = match_macro_invocation(&stmt) {
                let cand_name = cand_raw.to_ascii_uppercase();
                if let Some(macro_def) = macros.get(&cand_name).cloned() {
                    if let Some(lp) = label_prefix {
                        out.push(PreprocessedLine {
                            line_num: item.line_num,
                            source: item.source_text.clone(),
                            clean: lp,
                            from_include: item.from_include,
                            from_macro: item.from_macro,
                        });
                    } else if !item.from_include && !item.from_macro {
                        out.push(PreprocessedLine {
                            line_num: item.line_num,
                            source: item.source_text.clone(),
                            clean: String::new(),
                            from_include: false,
                            from_macro: false,
                        });
                    }

                    *macro_counter += 1;
                    let invoke_id = *macro_counter;
                    let actual_args = if args_str.is_empty() {
                        Vec::new()
                    } else {
                        split_macro_args(args_str)
                    };

                    let mut replacements: HashMap<String, String> = HashMap::new();
                    for (p_idx, param) in macro_def.params.iter().enumerate() {
                        let arg_val = actual_args.get(p_idx).cloned().unwrap_or_default();
                        replacements.insert(param.clone(), arg_val);
                    }

                    let mut expanded_body = Vec::new();
                    for b_line in &macro_def.body {
                        let b_clean = strip_comments(b_line).trim();
                        if let Some(locals_str) = match_local_directive(b_clean) {
                            for loc in locals_str.split(',').map(|s| s.trim()).filter(|s| !s.is_empty()) {
                                replacements.insert(
                                    loc.to_ascii_uppercase(),
                                    format!("??_{}_{}_{}", macro_def.name, invoke_id, loc),
                                );
                            }
                            continue;
                        }
                        let substituted = replace_identifiers_outside_strings(b_line, &replacements);
                        expanded_body.push(RawLine {
                            line_num: item.line_num,
                            raw: substituted.clone(),
                            source_text: substituted,
                            from_include: item.from_include,
                            from_macro: true,
                        });
                    }

                    let rec = expand_lines(
                        &expanded_body,
                        depth + 1,
                        macros,
                        macro_counter,
                        directives,
                        errors,
                    );
                    out.extend(rec);
                    i += 1;
                    continue;
                }
            }
        }

        out.push(PreprocessedLine {
            line_num: item.line_num,
            source: item.source_text.clone(),
            clean,
            from_include: item.from_include,
            from_macro: item.from_macro,
        });
        i += 1;
    }

    out
}

pub fn preprocess(source: &str) -> PreprocessResult {
    let mut directives = DirectiveMetadata::default();
    let mut errors: Vec<PreprocessError> = Vec::new();

    scan_device_mentions(source, &mut directives);

    let normalized = source.replace("\r\n", "\n").replace('\r', "\n");
    let user_lines: Vec<&str> = normalized.split('\n').collect();

    let mut raw_lines: Vec<RawLine> = Vec::new();
    let mut comment_delim: Option<char> = None;

    for (idx, &orig_line) in user_lines.iter().enumerate() {
        let line_num = idx + 1;
        let mut raw = orig_line.to_string();

        if let Some(delim) = comment_delim {
            if let Some(close_idx) = raw.find(delim) {
                raw = raw[close_idx + delim.len_utf8()..].to_string();
                comment_delim = None;
            } else {
                raw_lines.push(RawLine {
                    line_num,
                    raw: String::new(),
                    source_text: orig_line.to_string(),
                    from_include: false,
                    from_macro: false,
                });
                continue;
            }
        }

        let without_hash = extract_hash_directives(&raw, &mut directives);
        let trimmed = strip_comments(&without_hash).trim().to_string();

        // COMMENT <delim> ... <delim>
        if let Some((delim, rest)) = match_comment_directive(&trimmed) {
            let new_raw = if let Some(close_idx) = rest.find(delim) {
                rest[close_idx + delim.len_utf8()..].to_string()
            } else {
                comment_delim = Some(delim);
                String::new()
            };
            raw_lines.push(RawLine {
                line_num,
                raw: new_raw,
                source_text: orig_line.to_string(),
                from_include: false,
                from_macro: false,
            });
            continue;
        }

        // NAME "foo"
        if let Some(name) = match_name_directive(&trimmed) {
            directives.program_name = Some(name);
            raw_lines.push(RawLine {
                line_num,
                raw: String::new(),
                source_text: orig_line.to_string(),
                from_include: false,
                from_macro: false,
            });
            continue;
        }

        // INCLUDE 'emu8086.inc' or INCLUDE "emu8086.inc"
        if let Some(inc_raw) = match_include_directive(&trimmed) {
            let inc_lower = inc_raw.trim().to_ascii_lowercase();
            let inc_file = inc_lower.rsplit(['/', '\\']).next().unwrap_or(&inc_lower);
            raw_lines.push(RawLine {
                line_num,
                raw: String::new(),
                source_text: orig_line.to_string(),
                from_include: false,
                from_macro: false,
            });
            if inc_file == "emu8086.inc" {
                let inc_norm = EMU8086_INC_SOURCE.replace("\r\n", "\n");
                for inc_line in inc_norm.split('\n') {
                    raw_lines.push(RawLine {
                        line_num,
                        raw: inc_line.to_string(),
                        source_text: inc_line.to_string(),
                        from_include: true,
                        from_macro: false,
                    });
                }
            } else {
                errors.push(PreprocessError {
                    line: line_num,
                    message: format!(
                        "Unknown include file '{}' (only emu8086.inc is bundled)",
                        inc_raw
                    ),
                    severity: "warning".to_string(),
                });
            }
            continue;
        }

        raw_lines.push(RawLine {
            line_num,
            raw: without_hash,
            source_text: orig_line.to_string(),
            from_include: false,
            from_macro: false,
        });
    }

    let mut macros: HashMap<String, MacroDef> = HashMap::new();
    let mut macro_counter: usize = 0;

    let lines = expand_lines(
        &raw_lines,
        0,
        &mut macros,
        &mut macro_counter,
        &mut directives,
        &mut errors,
    );

    PreprocessResult {
        lines,
        directives,
        errors,
    }
}

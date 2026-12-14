//! Pure-Rust model for `frmVars` and `frmExtendedViewer` (testable without GTK).

use crate::cpu::Cpu8086;
use crate::types::{phys_addr, AssemblerResult, VarFormatHint};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarSize {
    Byte,
    Word,
    Dword,
    Qword,
    Tword,
    Float32,
}

impl VarSize {
    pub const ALL: [VarSize; 6] = [
        VarSize::Byte,
        VarSize::Word,
        VarSize::Dword,
        VarSize::Qword,
        VarSize::Tword,
        VarSize::Float32,
    ];

    pub fn byte_len(self) -> usize {
        match self {
            VarSize::Byte => 1,
            VarSize::Word => 2,
            VarSize::Dword | VarSize::Float32 => 4,
            VarSize::Qword => 8,
            VarSize::Tword => 10,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            VarSize::Byte => "byte",
            VarSize::Word => "word",
            VarSize::Dword => "dword",
            VarSize::Qword => "qword",
            VarSize::Tword => "tword",
            VarSize::Float32 => "float32",
        }
    }

    pub fn short_tag(self) -> &'static str {
        match self {
            VarSize::Byte => "DB",
            VarSize::Word => "DW",
            VarSize::Dword => "DD",
            VarSize::Qword => "DQ",
            VarSize::Tword => "DT",
            VarSize::Float32 => "F32",
        }
    }

    pub fn type_badge(self, elements: usize) -> String {
        if elements > 1 {
            format!("{}[{}]", self.short_tag(), elements)
        } else {
            self.short_tag().to_string()
        }
    }

    pub fn from_symbol_size(sz: u8) -> Self {
        match sz {
            1 => VarSize::Byte,
            2 => VarSize::Word,
            4 => VarSize::Dword,
            8 => VarSize::Qword,
            10 => VarSize::Tword,
            _ => VarSize::Word,
        }
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&s| s == self).unwrap_or(1)
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(VarSize::Word)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VarShowAs {
    Unsigned,
    Signed,
    Hex,
    Ascii,
    String,
    Bin,
    Octal,
}

impl VarShowAs {
    pub const ALL: [VarShowAs; 7] = [
        VarShowAs::Unsigned,
        VarShowAs::Signed,
        VarShowAs::Hex,
        VarShowAs::Ascii,
        VarShowAs::String,
        VarShowAs::Bin,
        VarShowAs::Octal,
    ];

    pub fn label(self) -> &'static str {
        match self {
            VarShowAs::Unsigned => "unsigned",
            VarShowAs::Signed => "signed",
            VarShowAs::Hex => "hex",
            VarShowAs::Ascii => "ascii",
            VarShowAs::String => "string",
            VarShowAs::Bin => "bin",
            VarShowAs::Octal => "octal",
        }
    }

    pub fn next(self) -> Self {
        let i = self.index();
        Self::ALL[(i + 1) % Self::ALL.len()]
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|&v| v == self).unwrap_or(0)
    }

    pub fn from_index(idx: usize) -> Self {
        Self::ALL.get(idx).copied().unwrap_or(VarShowAs::Unsigned)
    }
}

#[derive(Debug, Clone)]
pub struct VarRowState {
    pub name: String,
    pub segment: u16,
    pub offset: u16,
    pub size: VarSize,
    pub elements: usize,
    pub show_as: VarShowAs,
    pub format_hint: VarFormatHint,
    pub user_overridden: bool,
    pub is_custom_watch: bool,
    pub kind: String,
    pub equ_value: Option<i64>,
    pub last_bytes: Vec<u8>,
    pub changed: bool,
}

impl VarRowState {
    pub fn phys_addresses(&self) -> Vec<usize> {
        if self.kind == "equ" {
            return Vec::new();
        }
        let total = self.size.byte_len().saturating_mul(self.elements.max(1));
        (0..total)
            .map(|i| phys_addr(self.segment, self.offset.wrapping_add(i as u16)))
            .collect()
    }

    pub fn formatted_value(&self) -> String {
        if self.kind == "equ" {
            let v = self.equ_value.unwrap_or(0);
            return format!("{} ({:04X}h)", v, (v as u16));
        }
        format_var_value(&self.last_bytes, self.size, self.elements, self.show_as)
    }
}

fn is_ascii_var_name(name: &str) -> bool {
    let u = name.to_ascii_uppercase();
    ["ASCII", "STR", "MSG", "TXT", "BUF", "CHAR", "METIN", "YAZI"]
        .iter()
        .any(|kw| u.contains(kw))
}

fn bytes_look_like_printable_ascii(bytes: &[u8]) -> bool {
    if bytes.len() < 2 {
        return false;
    }
    let mut printable = 0usize;
    for (idx, &b) in bytes.iter().enumerate() {
        if (0x20..=0x7E).contains(&b) {
            printable += 1;
        } else if idx + 1 == bytes.len() && (b == 0 || b == b'$') {
            // allow NUL / DOS '$' terminator
        } else {
            return false;
        }
    }
    printable >= 2
}

pub fn infer_smart_show_as(
    name: &str,
    size: VarSize,
    elements: usize,
    hint: VarFormatHint,
    bytes: &[u8],
) -> VarShowAs {
    if size == VarSize::Float32 {
        return VarShowAs::Unsigned;
    }
    if size == VarSize::Tword {
        return VarShowAs::Hex;
    }
    if size == VarSize::Byte {
        match hint {
            VarFormatHint::String => return VarShowAs::String,
            VarFormatHint::Ascii => return VarShowAs::Ascii,
            _ => {}
        }
        if is_ascii_var_name(name) || bytes_look_like_printable_ascii(bytes) {
            return if elements > 1 {
                VarShowAs::String
            } else {
                VarShowAs::Ascii
            };
        }
    }
    match hint {
        VarFormatHint::Signed => VarShowAs::Signed,
        VarFormatHint::Hex => VarShowAs::Hex,
        VarFormatHint::Bin => VarShowAs::Bin,
        VarFormatHint::String => VarShowAs::String,
        VarFormatHint::Ascii => VarShowAs::Ascii,
        VarFormatHint::Unsigned | VarFormatHint::Default => VarShowAs::Unsigned,
    }
}

pub fn read_var_bytes(cpu: &Cpu8086, seg: u16, off: u16, total_bytes: usize) -> Vec<u8> {
    (0..total_bytes)
        .map(|i| cpu.read_mem8(seg, off.wrapping_add(i as u16)))
        .collect()
}

fn read_le_u64(chunk: &[u8]) -> u64 {
    let mut buf = [0u8; 8];
    let n = chunk.len().min(8);
    buf[..n].copy_from_slice(&chunk[..n]);
    u64::from_le_bytes(buf)
}

fn sign_extend_u64(raw: u64, byte_len: usize) -> i64 {
    match byte_len {
        1 => (raw as u8) as i8 as i64,
        2 => (raw as u16) as i16 as i64,
        4 => (raw as u32) as i32 as i64,
        _ => raw as i64,
    }
}

fn format_hex_element(raw: u64, byte_len: usize) -> String {
    let digits = byte_len * 2;
    let hex = format!("{:0width$X}", raw, width = digits);
    if hex.as_bytes()[0].is_ascii_digit() {
        format!("{}h", hex)
    } else {
        format!("0{}h", hex)
    }
}

fn format_ascii_bytes(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|&b| {
            if b == 0 {
                "NULL".to_string()
            } else if (0x20..=0x7E).contains(&b) {
                format!("'{}'", b as char)
            } else {
                format!("0{:02X}h", b)
            }
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn format_string_bytes(bytes: &[u8]) -> String {
    let mut out = String::from("\"");
    for &b in bytes {
        if b == 0 {
            break;
        } else if b == b'"' {
            out.push_str("\\\"");
        } else if (0x20..=0x7E).contains(&b) {
            out.push(b as char);
        } else {
            out.push('.');
        }
    }
    out.push('"');
    out
}

pub fn format_var_value(
    bytes: &[u8],
    size: VarSize,
    elements: usize,
    show_as: VarShowAs,
) -> String {
    let elem_len = size.byte_len();
    let count = elements.max(1);
    let total = elem_len.saturating_mul(count).min(bytes.len());
    let slice = &bytes[..total];

    if show_as == VarShowAs::String {
        return format_string_bytes(slice);
    }
    if show_as == VarShowAs::Ascii {
        return format_ascii_bytes(slice);
    }

    let mut parts = Vec::with_capacity(count);
    for chunk in slice.chunks(elem_len) {
        if chunk.len() < elem_len {
            break;
        }
        if size == VarSize::Float32 {
            let f = f32::from_le_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
            parts.push(match show_as {
                VarShowAs::Hex => format_hex_element(read_le_u64(chunk), 4),
                _ => format!("{:.4}", f),
            });
            continue;
        }
        if size == VarSize::Tword {
            let hex: String = chunk.iter().rev().map(|b| format!("{:02X}", b)).collect();
            let s = match show_as {
                VarShowAs::Bin => chunk
                    .iter()
                    .rev()
                    .map(|b| format!("{:08b}", b))
                    .collect::<Vec<_>>()
                    .join("_")
                    + "b",
                _ => {
                    if hex.as_bytes()[0].is_ascii_digit() {
                        format!("{}h", hex)
                    } else {
                        format!("0{}h", hex)
                    }
                }
            };
            parts.push(s);
            continue;
        }
        let raw = read_le_u64(chunk);
        let formatted = match show_as {
            VarShowAs::Unsigned => format!("{}", raw),
            VarShowAs::Signed => format!("{}", sign_extend_u64(raw, elem_len)),
            VarShowAs::Hex => format_hex_element(raw, elem_len),
            VarShowAs::Bin => format!("{:0width$b}b", raw, width = elem_len * 8),
            VarShowAs::Octal => format!("{:o}o", raw),
            VarShowAs::Ascii | VarShowAs::String => unreachable!(),
        };
        parts.push(formatted);
    }
    parts.join(", ")
}

pub fn format_multi_base_summary(bytes: &[u8], size: VarSize) -> String {
    if bytes.is_empty() {
        return String::from("(empty)");
    }
    let elem_len = size.byte_len().min(bytes.len());
    let first = &bytes[..elem_len];
    if size == VarSize::Tword {
        return format!("HEX: {}", format_var_value(first, size, 1, VarShowAs::Hex));
    }
    if size == VarSize::Float32 && first.len() == 4 {
        let f = f32::from_le_bytes([first[0], first[1], first[2], first[3]]);
        let raw = read_le_u64(first);
        return format!("F32: {}  |  HEX: {}", f, format_hex_element(raw, 4));
    }
    let raw = read_le_u64(first);
    let sgn = sign_extend_u64(raw, elem_len);
    let asc: String = bytes
        .iter()
        .take(16)
        .map(|&b| {
            if (0x20..=0x7E).contains(&b) {
                b as char
            } else {
                '.'
            }
        })
        .collect();
    format!(
        "UNS: {}  |  SGN: {}  |  HEX: {}  |  BIN: {:0width$b}b  |  ASCII: \"{}\"",
        raw,
        sgn,
        format_hex_element(raw, elem_len),
        raw,
        asc,
        width = (elem_len * 8).min(32)
    )
}

fn eval_simple_int_expr(raw: &str) -> Result<i128, String> {
    let t = raw.trim();
    if t.is_empty() {
        return Err("Empty expression".to_string());
    }
    if t.eq_ignore_ascii_case("NULL") {
        return Ok(0);
    }
    // Single char literal: 'A'
    if t.len() >= 3 && t.starts_with('\'') && t.ends_with('\'') {
        let inner = &t[1..t.len() - 1];
        let mut chars = inner.chars();
        if let (Some(ch), None) = (chars.next(), chars.next()) {
            return Ok((ch as u32 & 0xff) as i128);
        }
    }

    // Split on top-level + and - (respecting leading sign)
    let mut sum: i128 = 0;
    let mut term_start = 0usize;
    let mut sign: i128 = 1;
    let bytes = t.as_bytes();
    for i in 0..bytes.len() {
        let b = bytes[i];
        if (b == b'+' || b == b'-') && i > term_start {
            let term = t[term_start..i].trim();
            if !term.is_empty() {
                sum += sign * parse_single_int_literal(term)?;
                sign = if b == b'-' { -1 } else { 1 };
                term_start = i + 1;
            }
        } else if b == b'-' && i == term_start {
            sign = -sign;
            term_start = i + 1;
        } else if b == b'+' && i == term_start {
            term_start = i + 1;
        }
    }
    let last_term = t[term_start..].trim();
    if last_term.is_empty() {
        return Err(format!("cannot compute the expression: '{}'", raw));
    }
    sum += sign * parse_single_int_literal(last_term)?;
    Ok(sum)
}

fn parse_single_int_literal(raw: &str) -> Result<i128, String> {
    let s = raw.trim().replace('_', "");
    let u = s.to_ascii_uppercase();
    if let Some(body) = u.strip_prefix("0X") {
        return i128::from_str_radix(body, 16)
            .map_err(|_| format!("cannot compute the expression: '{}'", raw));
    }
    if let Some(body) = u.strip_prefix("0B") {
        return i128::from_str_radix(body, 2)
            .map_err(|_| format!("cannot compute the expression: '{}'", raw));
    }
    if let Some(body) = u.strip_suffix('H') {
        return i128::from_str_radix(body, 16)
            .map_err(|_| format!("cannot compute the expression: '{}'", raw));
    }
    if let Some(body) = u.strip_suffix('B') {
        if !body.is_empty() && body.bytes().all(|b| b == b'0' || b == b'1') {
            return i128::from_str_radix(body, 2)
                .map_err(|_| format!("cannot compute the expression: '{}'", raw));
        }
    }
    if let Some(body) = u.strip_suffix('O').or_else(|| u.strip_suffix('Q')) {
        return i128::from_str_radix(body, 8)
            .map_err(|_| format!("cannot compute the expression: '{}'", raw));
    }
    s.parse::<i128>()
        .map_err(|_| format!("cannot compute the expression: '{}'", raw))
}

fn check_range_and_encode(val: i128, size: VarSize) -> Result<Vec<u8>, String> {
    match size {
        VarSize::Byte => {
            if !(-128..=255).contains(&val) {
                return Err(format!("the value {} is out of the byte range (-128..255)", val));
            }
            Ok(vec![(val as i64 as u8)])
        }
        VarSize::Word => {
            if !(-32768..=65535).contains(&val) {
                return Err(format!("the value {} is out of the word range (-32768..65535)", val));
            }
            Ok(((val as i64) as u16).to_le_bytes().to_vec())
        }
        VarSize::Dword => {
            if val < i32::MIN as i128 || val > u32::MAX as i128 {
                return Err(format!("the value {} is out of the dword range", val));
            }
            Ok(((val as i64) as u32).to_le_bytes().to_vec())
        }
        VarSize::Qword => {
            if val < i64::MIN as i128 || val > u64::MAX as i128 {
                return Err(format!("the value {} is out of the qword range", val));
            }
            Ok((val as u64).to_le_bytes().to_vec())
        }
        VarSize::Tword => {
            let mut out = vec![0u8; 10];
            let low = (val as i64) as u64;
            out[..8].copy_from_slice(&low.to_le_bytes());
            if val < 0 {
                out[8] = 0xff;
                out[9] = 0xff;
            }
            Ok(out)
        }
        VarSize::Float32 => Ok((val as f32).to_le_bytes().to_vec()),
    }
}

fn split_edit_items(input: &str) -> Vec<&str> {
    let mut items = Vec::new();
    let mut start = 0usize;
    let mut quote: Option<u8> = None;
    let b = input.as_bytes();
    for i in 0..b.len() {
        let ch = b[i];
        if let Some(q) = quote {
            if ch == q {
                quote = None;
            }
        } else if ch == b'\'' || ch == b'"' {
            quote = Some(ch);
        } else if ch == b',' {
            items.push(input[start..i].trim());
            start = i + 1;
        }
    }
    items.push(input[start..].trim());
    items
}

pub fn parse_var_edit_input(
    input: &str,
    size: VarSize,
    _show_as: VarShowAs,
) -> Result<Vec<u8>, String> {
    let trimmed = input.trim();
    if trimmed.is_empty() {
        return Err("Empty input".to_string());
    }
    let mut out = Vec::new();
    for item in split_edit_items(trimmed) {
        if item.is_empty() {
            continue;
        }
        if item.len() >= 2 && item.starts_with('"') && item.ends_with('"') {
            let inner = &item[1..item.len() - 1];
            let mut chars = inner.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    if let Some(&next) = chars.peek() {
                        if next == '"' || next == '\\' {
                            chars.next();
                            out.push(next as u8);
                            continue;
                        }
                    }
                }
                out.push((c as u32 & 0xff) as u8);
            }
            continue;
        }
        if size == VarSize::Float32 {
            let f = item
                .parse::<f32>()
                .map_err(|_| format!("Invalid float32 '{}'", item))?;
            out.extend_from_slice(&f.to_le_bytes());
            continue;
        }
        let val = eval_simple_int_expr(item)?;
        out.extend_from_slice(&check_range_and_encode(val, size)?);
    }
    if out.is_empty() {
        return Err("No values parsed".to_string());
    }
    Ok(out)
}

#[derive(Debug, Default)]
pub struct VarsTableState {
    pub rows: Vec<VarRowState>,
    pub selected: Option<usize>,
    pub show_equ: bool,
    pub filter: String,
}

impl VarsTableState {
    pub fn sync_from_asm(&mut self, asm: Option<&AssemblerResult>, cpu: &Cpu8086) {
        let selected_name = self.selected_row().map(|r| r.name.clone());
        let old_map: std::collections::HashMap<String, VarRowState> = self
            .rows
            .iter()
            .filter(|r| !r.is_custom_watch)
            .map(|r| (r.name.clone(), r.clone()))
            .collect();
        let custom_watches: Vec<VarRowState> = self
            .rows
            .iter()
            .filter(|r| r.is_custom_watch)
            .cloned()
            .collect();

        let mut new_rows = Vec::new();
        if let Some(res) = asm {
            for sym in &res.symbols {
                if sym.kind != "var" && sym.kind != "equ" {
                    continue;
                }
                let prev = old_map.get(&sym.name);
                let (size, elements, show_as, user_overridden) = match prev {
                    Some(p) if p.user_overridden => (p.size, p.elements, p.show_as, true),
                    _ => {
                        let sz = VarSize::from_symbol_size(sym.size);
                        let el = sym.elements.max(1);
                        let bytes = if sym.kind == "equ" {
                            Vec::new()
                        } else {
                            read_var_bytes(
                                cpu,
                                sym.segment,
                                sym.offset,
                                sz.byte_len().saturating_mul(el),
                            )
                        };
                        let sa = infer_smart_show_as(&sym.name, sz, el, sym.format_hint, &bytes);
                        (sz, el, sa, false)
                    }
                };
                let bytes = if sym.kind == "equ" {
                    Vec::new()
                } else {
                    read_var_bytes(
                        cpu,
                        sym.segment,
                        sym.offset,
                        size.byte_len().saturating_mul(elements.max(1)),
                    )
                };
                new_rows.push(VarRowState {
                    name: sym.name.clone(),
                    segment: sym.segment,
                    offset: sym.offset,
                    size,
                    elements,
                    show_as,
                    format_hint: sym.format_hint,
                    user_overridden,
                    is_custom_watch: false,
                    kind: sym.kind.clone(),
                    equ_value: sym.value,
                    last_bytes: bytes,
                    changed: false,
                });
            }
        }
        new_rows.extend(custom_watches);
        self.rows = new_rows;

        self.selected = selected_name
            .and_then(|n| self.rows.iter().position(|r| r.name == n))
            .or_else(|| self.visible_indices().into_iter().next());
    }

    pub fn update_values(&mut self, cpu: &Cpu8086) {
        for row in &mut self.rows {
            if row.kind == "equ" {
                row.changed = false;
                continue;
            }
            let total = row.size.byte_len().saturating_mul(row.elements.max(1));
            let fresh = read_var_bytes(cpu, row.segment, row.offset, total);
            row.changed = !row.last_bytes.is_empty() && row.last_bytes != fresh;
            if !row.user_overridden {
                row.show_as = infer_smart_show_as(
                    &row.name,
                    row.size,
                    row.elements,
                    row.format_hint,
                    &fresh,
                );
            }
            row.last_bytes = fresh;
        }
    }

    pub fn visible_indices(&self) -> Vec<usize> {
        let q = self.filter.trim().to_ascii_uppercase();
        self.rows
            .iter()
            .enumerate()
            .filter(|(_, r)| {
                if !self.show_equ && r.kind == "equ" {
                    return false;
                }
                if !q.is_empty() && !r.name.to_ascii_uppercase().contains(&q) {
                    return false;
                }
                true
            })
            .map(|(i, _)| i)
            .collect()
    }

    pub fn selected_row(&self) -> Option<&VarRowState> {
        self.selected.and_then(|i| self.rows.get(i))
    }

    pub fn selected_row_mut(&mut self) -> Option<&mut VarRowState> {
        self.selected.and_then(|i| self.rows.get_mut(i))
    }

    pub fn ensure_selected_visible(&mut self) {
        let vis = self.visible_indices();
        if let Some(cur) = self.selected {
            if vis.contains(&cur) {
                return;
            }
        }
        self.selected = vis.into_iter().next();
    }

    pub fn move_selected_up(&mut self) {
        let vis = self.visible_indices();
        if let Some(cur) = self.selected {
            if let Some(pos) = vis.iter().position(|&idx| idx == cur) {
                if pos > 0 {
                    let prev = vis[pos - 1];
                    self.rows.swap(cur, prev);
                    self.selected = Some(prev);
                }
            }
        }
    }

    pub fn move_selected_down(&mut self) {
        let vis = self.visible_indices();
        if let Some(cur) = self.selected {
            if let Some(pos) = vis.iter().position(|&idx| idx == cur) {
                if pos + 1 < vis.len() {
                    let next = vis[pos + 1];
                    self.rows.swap(cur, next);
                    self.selected = Some(next);
                }
            }
        }
    }

    pub fn add_custom_watch(
        &mut self,
        name: String,
        seg: u16,
        off: u16,
        size: VarSize,
        elements: usize,
        cpu: &Cpu8086,
    ) -> usize {
        let el = elements.max(1);
        let bytes = read_var_bytes(cpu, seg, off, size.byte_len().saturating_mul(el));
        let show_as = infer_smart_show_as(&name, size, el, VarFormatHint::Default, &bytes);
        self.rows.push(VarRowState {
            name,
            segment: seg,
            offset: off,
            size,
            elements: el,
            show_as,
            format_hint: VarFormatHint::Default,
            user_overridden: true,
            is_custom_watch: true,
            kind: "watch".to_string(),
            equ_value: None,
            last_bytes: bytes,
            changed: false,
        });
        let idx = self.rows.len() - 1;
        self.selected = Some(idx);
        idx
    }

    pub fn reset_selected_auto(&mut self) {
        if let Some(row) = self.selected_row_mut() {
            row.user_overridden = false;
            row.show_as = infer_smart_show_as(
                &row.name,
                row.size,
                row.elements,
                row.format_hint,
                &row.last_bytes,
            );
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExtViewerTarget {
    Reg(String),
    Mem { seg: u16, off: u16, is_word: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExtField {
    Hex,
    Unsigned,
    Signed,
    Octal,
    Binary,
    Ascii,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExtByteFields {
    pub name: String,
    pub hex: String,
    pub unsigned: String,
    pub signed: String,
    pub octal: String,
    pub binary: String,
    pub ascii: String,
}

pub struct ExtFormatted {
    pub title: String,
    pub hex: String,
    pub unsigned: String,
    pub signed: String,
    pub octal: String,
    pub binary: String,
    pub ascii: String,
    pub hi: ExtByteFields,
    pub lo: ExtByteFields,
}

pub fn is_byte_reg(name: &str) -> bool {
    matches!(
        name.to_ascii_uppercase().as_str(),
        "AH" | "AL" | "BH" | "BL" | "CH" | "CL" | "DH" | "DL"
    )
}

pub fn read_target_u16(cpu: &Cpu8086, target: &ExtViewerTarget) -> u16 {
    match target {
        ExtViewerTarget::Reg(name) => match name.as_str() {
            "AX" => cpu.regs.ax,
            "AH" => (cpu.regs.ax >> 8) & 0xFF,
            "AL" => cpu.regs.ax & 0xFF,
            "BX" => cpu.regs.bx,
            "BH" => (cpu.regs.bx >> 8) & 0xFF,
            "BL" => cpu.regs.bx & 0xFF,
            "CX" => cpu.regs.cx,
            "CH" => (cpu.regs.cx >> 8) & 0xFF,
            "CL" => cpu.regs.cx & 0xFF,
            "DX" => cpu.regs.dx,
            "DH" => (cpu.regs.dx >> 8) & 0xFF,
            "DL" => cpu.regs.dx & 0xFF,
            "SP" => cpu.regs.sp,
            "BP" => cpu.regs.bp,
            "SI" => cpu.regs.si,
            "DI" => cpu.regs.di,
            "CS" => cpu.regs.cs,
            "DS" => cpu.regs.ds,
            "ES" => cpu.regs.es,
            "SS" => cpu.regs.ss,
            "IP" => cpu.regs.ip,
            "FLAGS" => cpu.regs.flags,
            _ => 0,
        },
        ExtViewerTarget::Mem { seg, off, is_word } => {
            if *is_word {
                cpu.read_mem16(*seg, *off)
            } else {
                cpu.read_mem8(*seg, *off) as u16
            }
        }
    }
}

pub fn write_target_u16(cpu: &mut Cpu8086, target: &ExtViewerTarget, val: u16) {
    match target {
        ExtViewerTarget::Reg(name) => match name.as_str() {
            "AX" => cpu.regs.ax = val,
            "AH" => cpu.regs.ax = (cpu.regs.ax & 0x00FF) | ((val & 0xFF) << 8),
            "AL" => cpu.regs.ax = (cpu.regs.ax & 0xFF00) | (val & 0xFF),
            "BX" => cpu.regs.bx = val,
            "BH" => cpu.regs.bx = (cpu.regs.bx & 0x00FF) | ((val & 0xFF) << 8),
            "BL" => cpu.regs.bx = (cpu.regs.bx & 0xFF00) | (val & 0xFF),
            "CX" => cpu.regs.cx = val,
            "CH" => cpu.regs.cx = (cpu.regs.cx & 0x00FF) | ((val & 0xFF) << 8),
            "CL" => cpu.regs.cx = (cpu.regs.cx & 0xFF00) | (val & 0xFF),
            "DX" => cpu.regs.dx = val,
            "DH" => cpu.regs.dx = (cpu.regs.dx & 0x00FF) | ((val & 0xFF) << 8),
            "DL" => cpu.regs.dx = (cpu.regs.dx & 0xFF00) | (val & 0xFF),
            "SP" => cpu.regs.sp = val,
            "BP" => cpu.regs.bp = val,
            "SI" => cpu.regs.si = val,
            "DI" => cpu.regs.di = val,
            "CS" => cpu.regs.cs = val,
            "DS" => cpu.regs.ds = val,
            "ES" => cpu.regs.es = val,
            "SS" => cpu.regs.ss = val,
            "IP" => cpu.regs.ip = val,
            "FLAGS" => cpu.regs.flags = val,
            _ => {}
        },
        ExtViewerTarget::Mem { seg, off, is_word } => {
            if *is_word {
                cpu.write_mem16(*seg, *off, val);
            } else {
                cpu.write_mem8(*seg, *off, (val & 0xff) as u8);
            }
        }
    }
}

pub fn write_target_byte(
    cpu: &mut Cpu8086,
    target: &ExtViewerTarget,
    is_high: bool,
    byte_val: u8,
) {
    if matches!(target, ExtViewerTarget::Mem { is_word: false, .. }) {
        if !is_high {
            write_target_u16(cpu, target, byte_val as u16);
        }
        return;
    }
    let cur = read_target_u16(cpu, target);
    let next = if is_high {
        (cur & 0x00FF) | ((byte_val as u16) << 8)
    } else {
        (cur & 0xFF00) | (byte_val as u16)
    };
    write_target_u16(cpu, target, next);
}

fn format_byte_fields(name: &str, b: u8) -> ExtByteFields {
    let ch = if (0x20..=0x7E).contains(&b) { b as char } else { '.' };
    ExtByteFields {
        name: name.to_string(),
        hex: format!("{:02X}", b),
        unsigned: format!("{}", b),
        signed: format!("{}", b as i8),
        octal: format!("{:o}", b),
        binary: format!("{:08b}", b),
        ascii: format!("'{}'", ch),
    }
}

pub fn infer_mem_is_word(vars: &VarsTableState, seg: u16, off: u16) -> bool {
    let target_pa = phys_addr(seg, off);
    if let Some(row) = vars
        .rows
        .iter()
        .find(|r| r.kind != "equ" && phys_addr(r.segment, r.offset) == target_pa)
    {
        row.size != VarSize::Byte
    } else {
        true
    }
}

pub fn format_ext_fields(cpu: &Cpu8086, target: &ExtViewerTarget) -> ExtFormatted {
    let auto_is_word = match target {
        ExtViewerTarget::Reg(r) => !is_byte_reg(r),
        ExtViewerTarget::Mem { is_word, .. } => *is_word,
    };
    format_ext_fields_mode(cpu, target, auto_is_word)
}

pub fn format_ext_fields_mode(
    cpu: &Cpu8086,
    target: &ExtViewerTarget,
    is_word: bool,
) -> ExtFormatted {
    let val = read_target_u16(cpu, target);
    let masked = if is_word { val } else { val & 0xff };
    let mode_tag = if is_word { "Word" } else { "Byte" };
    let title = match target {
        ExtViewerTarget::Reg(r) => format!("Register: {} ({})", r, mode_tag),
        ExtViewerTarget::Mem { seg, off, .. } => {
            format!("Memory: {:04X}:{:04X} ({})", seg, off, mode_tag)
        }
    };
    let hex = if is_word {
        format!("{:04X}", masked)
    } else {
        format!("{:02X}", masked)
    };
    let unsigned = format!("{}", masked);
    let signed = if is_word {
        format!("{}", masked as i16)
    } else {
        format!("{}", (masked as u8) as i8)
    };
    let octal = format!("{:o}", masked);
    let binary = if is_word {
        format!("{:016b}", masked)
    } else {
        format!("{:08b}", masked)
    };
    let ascii = if is_word {
        let hi = ((masked >> 8) & 0xff) as u8;
        let lo = (masked & 0xff) as u8;
        let c1 = if (0x20..=0x7E).contains(&hi) { hi as char } else { '.' };
        let c2 = if (0x20..=0x7E).contains(&lo) { lo as char } else { '.' };
        format!("'{}' '{}'", c1, c2)
    } else {
        let lo = (masked & 0xff) as u8;
        let c = if (0x20..=0x7E).contains(&lo) { lo as char } else { '.' };
        format!("'{}'", c)
    };
    let (hi, lo) = match target {
        ExtViewerTarget::Reg(r) => match r.as_str() {
            "AX" | "AH" | "AL" => (
                format_byte_fields("AH", (cpu.regs.ax >> 8) as u8),
                format_byte_fields("AL", (cpu.regs.ax & 0xFF) as u8),
            ),
            "BX" | "BH" | "BL" => (
                format_byte_fields("BH", (cpu.regs.bx >> 8) as u8),
                format_byte_fields("BL", (cpu.regs.bx & 0xFF) as u8),
            ),
            "CX" | "CH" | "CL" => (
                format_byte_fields("CH", (cpu.regs.cx >> 8) as u8),
                format_byte_fields("CL", (cpu.regs.cx & 0xFF) as u8),
            ),
            "DX" | "DH" | "DL" => (
                format_byte_fields("DH", (cpu.regs.dx >> 8) as u8),
                format_byte_fields("DL", (cpu.regs.dx & 0xFF) as u8),
            ),
            _ => (
                format_byte_fields("High", (val >> 8) as u8),
                format_byte_fields("Low", (val & 0xFF) as u8),
            ),
        },
        ExtViewerTarget::Mem { is_word: true, .. } => (
            format_byte_fields("High", (val >> 8) as u8),
            format_byte_fields("Low", (val & 0xFF) as u8),
        ),
        ExtViewerTarget::Mem { is_word: false, .. } => (
            format_byte_fields("High", 0),
            format_byte_fields("Byte", (val & 0xFF) as u8),
        ),
    };
    ExtFormatted {
        title,
        hex,
        unsigned,
        signed,
        octal,
        binary,
        ascii,
        hi,
        lo,
    }
}

pub fn parse_ext_field(field: ExtField, text: &str, is_word: bool) -> Result<u16, String> {
    let t = text.trim();
    if t.is_empty() {
        return Err("Empty value".to_string());
    }
    let val: u16 = match field {
        ExtField::Hex => {
            let clean = t
                .trim_start_matches("0x")
                .trim_start_matches("0X")
                .trim_end_matches(['h', 'H']);
            u16::from_str_radix(clean, 16).map_err(|_| format!("Invalid hex '{}'", t))?
        }
        ExtField::Unsigned => t
            .parse::<u16>()
            .map_err(|_| format!("Invalid unsigned '{}'", t))?,
        ExtField::Signed => {
            if is_word {
                t.parse::<i16>()
                    .map(|v| v as u16)
                    .map_err(|_| format!("Invalid signed word '{}'", t))?
            } else {
                t.parse::<i8>()
                    .map(|v| (v as u8) as u16)
                    .map_err(|_| format!("Invalid signed byte '{}'", t))?
            }
        }
        ExtField::Octal => {
            let clean = t.trim_end_matches(['o', 'O', 'q', 'Q']);
            u16::from_str_radix(clean, 8).map_err(|_| format!("Invalid octal '{}'", t))?
        }
        ExtField::Binary => {
            let clean = t
                .replace('_', "")
                .trim_start_matches("0b")
                .trim_start_matches("0B")
                .trim_end_matches(['b', 'B'])
                .to_string();
            u16::from_str_radix(&clean, 2).map_err(|_| format!("Invalid binary '{}'", t))?
        }
        ExtField::Ascii => {
            let mut cleaned: Vec<u8> = Vec::new();
            let mut in_quotes = false;
            for c in t.chars() {
                if c == '\'' {
                    in_quotes = !in_quotes;
                } else if c == ' ' && !in_quotes {
                    continue;
                } else {
                    cleaned.push((c as u32 & 0xff) as u8);
                }
            }
            if cleaned.is_empty() {
                return Err("Empty ASCII".to_string());
            }
            if is_word && cleaned.len() >= 2 {
                ((cleaned[0] as u16) << 8) | (cleaned[1] as u16)
            } else {
                cleaned[0] as u16
            }
        }
    };
    Ok(if is_word { val } else { val & 0xff })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembler::assemble;

    #[test]
    fn smart_vars_scenario_detects_sizes_arrays_and_ascii_string() {
        let src = r#"org 100h
mov ax, SAYI
hlt
SAYI dw 51827
BASAMAKLAR dw 5, 1, 8, 2, 7
TERS dw 7, 2, 8, 1, 5
CARPIM dw 560
ASCII db "51827"
K EQU 42
"#;
        let res = assemble(src);
        assert!(res.ok, "{:?}", res.errors);
        let mut cpu = Cpu8086::new();
        cpu.load_program(&res);

        let mut table = VarsTableState::default();
        table.sync_from_asm(Some(&res), &cpu);

        let find = |n: &str| table.rows.iter().find(|r| r.name == n).unwrap();
        assert_eq!(find("SAYI").size, VarSize::Word);
        assert_eq!(find("SAYI").formatted_value(), "51827");

        assert_eq!(find("BASAMAKLAR").elements, 5);
        assert_eq!(find("BASAMAKLAR").formatted_value(), "5, 1, 8, 2, 7");

        assert_eq!(find("TERS").formatted_value(), "7, 2, 8, 1, 5");
        assert_eq!(find("CARPIM").formatted_value(), "560");

        assert_eq!(find("ASCII").size, VarSize::Byte);
        assert_eq!(find("ASCII").elements, 5);
        assert_eq!(find("ASCII").show_as, VarShowAs::String);
        assert_eq!(find("ASCII").formatted_value(), "\"51827\"");

        // EQU is hidden by default in visible_indices
        assert!(!table.visible_indices().iter().any(|&i| table.rows[i].name == "K"));
        table.show_equ = true;
        assert!(table.visible_indices().iter().any(|&i| table.rows[i].name == "K"));
    }

    #[test]
    fn user_override_persists_across_updates_and_resets_with_auto() {
        let res = assemble("org 100h\nhlt\nASCII db \"51827\"\n");
        let mut cpu = Cpu8086::new();
        cpu.load_program(&res);

        let mut table = VarsTableState::default();
        table.sync_from_asm(Some(&res), &cpu);
        assert_eq!(table.rows[0].show_as, VarShowAs::String);

        table.rows[0].show_as = VarShowAs::Hex;
        table.rows[0].user_overridden = true;
        table.update_values(&cpu);
        assert_eq!(table.rows[0].show_as, VarShowAs::Hex);

        table.selected = Some(0);
        table.reset_selected_auto();
        assert!(!table.rows[0].user_overridden);
        assert_eq!(table.rows[0].show_as, VarShowAs::String);
    }

    #[test]
    fn parse_var_edit_input_handles_strings_arrays_exprs_and_bounds() {
        assert_eq!(
            parse_var_edit_input("\"51827\"", VarSize::Byte, VarShowAs::String).unwrap(),
            b"51827".to_vec()
        );
        assert_eq!(
            parse_var_edit_input("NULL, 'A', 10+5, 0FFh", VarSize::Byte, VarShowAs::Unsigned).unwrap(),
            vec![0, b'A', 15, 0xff]
        );
        assert_eq!(
            parse_var_edit_input("-5, 51827", VarSize::Word, VarShowAs::Signed).unwrap(),
            vec![0xfb, 0xff, 0x73, 0xca]
        );
        assert!(parse_var_edit_input("300", VarSize::Byte, VarShowAs::Unsigned).is_err());
        assert!(parse_var_edit_input("10+", VarSize::Word, VarShowAs::Unsigned).is_err());
    }

    #[test]
    fn ext_viewer_target_and_six_bases_roundtrip() {
        let mut cpu = Cpu8086::new();
        cpu.regs.ax = 0x4142; // 'A' 'B'
        let reg_t = ExtViewerTarget::Reg("AX".to_string());
        let fmt = format_ext_fields(&cpu, &reg_t);
        assert_eq!(fmt.hex, "4142");
        assert_eq!(fmt.unsigned, "16706");
        assert_eq!(fmt.ascii, "'A' 'B'");

        assert_eq!(parse_ext_field(ExtField::Hex, "0ABCDh", true).unwrap(), 0xABCD);
        assert_eq!(parse_ext_field(ExtField::Signed, "-5", false).unwrap(), 0xFB);
        assert_eq!(parse_ext_field(ExtField::Octal, "12o", true).unwrap(), 10);
        assert_eq!(parse_ext_field(ExtField::Binary, "1010_0101b", false).unwrap(), 0xA5);
        assert_eq!(parse_ext_field(ExtField::Ascii, "'A' 'B'", true).unwrap(), 0x4142);
        assert_eq!(parse_ext_field(ExtField::Ascii, "' '", false).unwrap(), 0x20);
        assert_eq!(parse_ext_field(ExtField::Ascii, "'A '", true).unwrap(), 0x4120);

        let mem_t = ExtViewerTarget::Mem {
            seg: 0x0700,
            off: 0x0200,
            is_word: true,
        };
        write_target_u16(&mut cpu, &mem_t, 0x1234);
        assert_eq!(read_target_u16(&cpu, &mem_t), 0x1234);
    }

    #[test]
    fn ext_viewer_sub_registers_ah_al() {
        let mut cpu = Cpu8086::new();
        cpu.regs.ax = 0x41FF; // AH='A' (65), AL=255 (-1)
        let ax_t = ExtViewerTarget::Reg("AX".to_string());
        let ax_fmt = format_ext_fields(&cpu, &ax_t);
        assert_eq!(ax_fmt.hi.name, "AH");
        assert_eq!(ax_fmt.hi.hex, "41");
        assert_eq!(ax_fmt.hi.unsigned, "65");
        assert_eq!(ax_fmt.hi.signed, "65");
        assert_eq!(ax_fmt.hi.octal, "101");
        assert_eq!(ax_fmt.hi.binary, "01000001");
        assert_eq!(ax_fmt.hi.ascii, "'A'");
        assert_eq!(ax_fmt.lo.name, "AL");
        assert_eq!(ax_fmt.lo.hex, "FF");
        assert_eq!(ax_fmt.lo.unsigned, "255");
        assert_eq!(ax_fmt.lo.signed, "-1");
        assert_eq!(ax_fmt.lo.octal, "377");
        assert_eq!(ax_fmt.lo.binary, "11111111");
        assert_eq!(ax_fmt.lo.ascii, "'.'");

        write_target_byte(&mut cpu, &ax_t, true, 0x42);
        assert_eq!(cpu.regs.ax, 0x42FF);
        write_target_byte(&mut cpu, &ax_t, false, 0x10);
        assert_eq!(cpu.regs.ax, 0x4210);

        let ah_t = ExtViewerTarget::Reg("AH".to_string());
        assert_eq!(read_target_u16(&cpu, &ah_t), 0x42);
        write_target_u16(&mut cpu, &ah_t, 0x43);
        assert_eq!(cpu.regs.ax, 0x4310);

        let al_t = ExtViewerTarget::Reg("AL".to_string());
        write_target_u16(&mut cpu, &al_t, 0x20);
        assert_eq!(cpu.regs.ax, 0x4320);
        let al_fmt = format_ext_fields(&cpu, &al_t);
        assert_eq!(al_fmt.hex, "20");
        assert_eq!(al_fmt.binary, "00100000");

        let ax_byte_fmt = format_ext_fields_mode(&cpu, &ax_t, false);
        assert_eq!(ax_byte_fmt.title, "Register: AX (Byte)");
        assert_eq!(ax_byte_fmt.hex, "20");
        assert_eq!(ax_byte_fmt.binary, "00100000");

        let mut vars = VarsTableState::default();
        vars.rows.push(VarRowState {
            name: "bvar".into(),
            segment: 0x0700,
            offset: 0x0100,
            size: VarSize::Byte,
            elements: 1,
            show_as: VarShowAs::Unsigned,
            format_hint: VarFormatHint::Default,
            user_overridden: false,
            is_custom_watch: false,
            kind: "var".into(),
            equ_value: None,
            last_bytes: vec![0x11],
            changed: false,
        });
        vars.rows.push(VarRowState {
            name: "wvar".into(),
            segment: 0x0700,
            offset: 0x0102,
            size: VarSize::Word,
            elements: 1,
            show_as: VarShowAs::Unsigned,
            format_hint: VarFormatHint::Default,
            user_overridden: false,
            is_custom_watch: false,
            kind: "var".into(),
            equ_value: None,
            last_bytes: vec![0x22, 0x33],
            changed: false,
        });
        assert!(!infer_mem_is_word(&vars, 0x0700, 0x0100));
        assert!(infer_mem_is_word(&vars, 0x0700, 0x0102));
        assert!(infer_mem_is_word(&vars, 0x0700, 0x0200));
    }
}

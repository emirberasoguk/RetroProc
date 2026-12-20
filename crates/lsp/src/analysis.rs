use std::collections::HashMap;
use std::path::PathBuf;

use lsp_types::{
    CodeAction, CodeActionKind, CodeActionOrCommand, CompletionItem, CompletionItemKind,
    Diagnostic, DiagnosticSeverity, DocumentSymbolResponse, FoldingRange, FoldingRangeKind,
    GotoDefinitionResponse, Hover, HoverContents, InlayHint, InlayHintKind, InlayHintLabel,
    Location, MarkupContent, MarkupKind, Position, PrepareRenameResponse, Range, SemanticToken,
    SemanticTokenType, SemanticTokens, SemanticTokensResult, SymbolInformation, SymbolKind,
    TextEdit, WorkspaceEdit,
};

use retroproc_core::asm_scan::{self, SymKind};

use crate::document::{
    byte_col_to_lsp_col, make_range, path_to_uri, position_to_offset, uri_to_path, Document,
    PositionEncoding,
};
use crate::instr_info;
use crate::knowledge::{
    self, Locale, DIRECTIVES, INSTRUCTIONS, INT21H_FUNCTIONS, INTERRUPTS, MACROS, REGISTERS,
    VIRTUAL_PORTS,
};

pub const SEMANTIC_TOKEN_TYPES: &[SemanticTokenType] = &[
    SemanticTokenType::KEYWORD,  // 0
    SemanticTokenType::VARIABLE, // 1
    SemanticTokenType::MACRO,    // 2
    SemanticTokenType::NUMBER,   // 3
    SemanticTokenType::STRING,   // 4
    SemanticTokenType::COMMENT,  // 5
    SemanticTokenType::FUNCTION, // 6
    SemanticTokenType::new("label"), // 7
    SemanticTokenType::PROPERTY, // 8
    SemanticTokenType::ENUM_MEMBER, // 9
    SemanticTokenType::NAMESPACE, // 10
];

const TOK_KEYWORD: u32 = 0;
const TOK_VARIABLE: u32 = 1;
const TOK_MACRO: u32 = 2;
const TOK_NUMBER: u32 = 3;
const TOK_STRING: u32 = 4;
const TOK_COMMENT: u32 = 5;
const TOK_FUNCTION: u32 = 6;
const TOK_LABEL: u32 = 7;
const TOK_DATA: u32 = 8;
const TOK_CONST: u32 = 9;
const TOK_SEGMENT: u32 = 10;

pub fn diagnostics(doc: &mut Document, encoding: PositionEncoding) -> Vec<Diagnostic> {
    let text = doc.text.clone();
    let lines: Vec<&str> = text.split('\n').collect();
    let line_count = lines.len().max(1);
    let asm = doc.assembly();

    let mut out: Vec<Diagnostic> = asm
        .errors
        .iter()
        .map(|err| {
            let line_idx = err.line.saturating_sub(1).min(line_count - 1);
            let line_str = lines.get(line_idx).copied().unwrap_or("");
            let line_clean = line_str.strip_suffix('\r').unwrap_or(line_str);
            let byte_col = err.column.unwrap_or(1).saturating_sub(1).min(line_clean.len());
            let start_char = byte_col_to_lsp_col(line_clean, byte_col, encoding);
            let end_char = byte_col_to_lsp_col(line_clean, line_clean.len(), encoding).max(start_char);

            let severity = if err.severity.eq_ignore_ascii_case("warning") {
                DiagnosticSeverity::WARNING
            } else {
                DiagnosticSeverity::ERROR
            };

            Diagnostic {
                range: Range::new(
                    Position::new(line_idx as u32, start_char),
                    Position::new(line_idx as u32, end_char),
                ),
                severity: Some(severity),
                code: None,
                code_description: None,
                source: Some("retroproc-lsp".to_string()),
                message: err.message.clone(),
                related_information: None,
                tags: None,
                data: None,
            }
        })
        .collect();
    out.extend(crate::server_ext::extra_diagnostics(doc, encoding));
    out
}

pub fn semantic_tokens(doc: &Document, encoding: PositionEncoding) -> SemanticTokensResult {
    let mut data = Vec::new();
    let mut prev_line = 0u32;
    let mut prev_start = 0u32;
    let names: HashMap<String, u32> = asm_scan::scan(&doc.text)
        .into_iter()
        .map(|s| {
            let tok = match s.kind {
                SymKind::Segment => TOK_SEGMENT,
                SymKind::Proc => TOK_FUNCTION,
                SymKind::Macro => TOK_MACRO,
                SymKind::Label => TOK_LABEL,
                SymKind::Data => TOK_DATA,
                SymKind::Const => TOK_CONST,
            };
            (s.name.to_ascii_uppercase(), tok)
        })
        .collect();

    for (line_idx, raw_line) in doc.text.split('\n').enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let spans = lex_line_tokens(line, &names);
        for (start_byte, len_byte, tok_type) in spans {
            let start_col = byte_col_to_lsp_col(line, start_byte, encoding);
            let end_col = byte_col_to_lsp_col(line, start_byte + len_byte, encoding);
            let length = end_col.saturating_sub(start_col);
            if length == 0 {
                continue;
            }
            let line_u32 = line_idx as u32;
            let delta_line = line_u32 - prev_line;
            let delta_start = if delta_line == 0 {
                start_col - prev_start
            } else {
                start_col
            };
            data.push(SemanticToken {
                delta_line,
                delta_start,
                length,
                token_type: tok_type,
                token_modifiers_bitset: 0,
            });
            prev_line = line_u32;
            prev_start = start_col;
        }
    }

    SemanticTokensResult::Tokens(SemanticTokens {
        result_id: None,
        data,
    })
}

fn lex_line_tokens(line: &str, names: &HashMap<String, u32>) -> Vec<(usize, usize, u32)> {
    let bytes = line.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;

    while i < bytes.len() {
        let b = bytes[i];
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        if b == b';' {
            out.push((i, bytes.len() - i, TOK_COMMENT));
            break;
        }
        if b == b'\'' || b == b'"' {
            let quote = b;
            let start = i;
            i += 1;
            while i < bytes.len() && bytes[i] != quote {
                i += 1;
            }
            if i < bytes.len() {
                i += 1;
            }
            out.push((start, i - start, TOK_STRING));
            continue;
        }
        if is_ident_start(b) {
            let start = i;
            while i < bytes.len() && is_ident_continue(bytes[i]) {
                i += 1;
            }
            let word = &line[start..i];
            let tok = if knowledge::is_instruction(word) || knowledge::is_directive(word) {
                TOK_KEYWORD
            } else if knowledge::is_register(word) {
                TOK_VARIABLE
            } else if knowledge::is_macro(word) {
                TOK_MACRO
            } else if let Some(&tok) = names.get(&word.to_ascii_uppercase()) {
                tok
            } else {
                continue;
            };
            out.push((start, i - start, tok));
            continue;
        }
        if b.is_ascii_digit() {
            let start = i;
            while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            out.push((start, i - start, TOK_NUMBER));
            continue;
        }
        i += 1;
    }
    out
}

pub fn hover(
    doc: &mut Document,
    pos: Position,
    encoding: PositionEncoding,
    locale: Locale,
) -> Option<Hover> {
    let text = doc.text.clone();
    let offset = position_to_offset(&text, pos, encoding);
    let line_slice = line_at_offset(&text, offset);

    if is_inside_comment_or_string(line_slice, offset_in_line(&text, offset)) {
        return None;
    }

    let (word, word_start, word_end) = token_at_offset(&text, offset)?;
    let range = make_range(&text, word_start, word_end, encoding);

    // Check contextual INT <num> or IN/OUT <port>
    if let Some(num) = parse_asm_number(&word) {
        let up_line = strip_comment(line_slice).to_ascii_uppercase();
        if up_line.contains("INT ") || up_line.contains("INT\t") {
            if let Ok(int_num) = u8::try_from(num) {
                if let Some(desc) = knowledge::lookup_interrupt(int_num, locale) {
                    return Some(markdown_hover(
                        format!("**`INT {:02X}h`**\n\n{}", int_num, desc),
                        Some(range),
                    ));
                }
            }
        }
        if up_line.contains("OUT ")
            || up_line.contains("OUT\t")
            || up_line.contains("IN ")
            || up_line.contains("IN\t")
        {
            if let Ok(port) = u16::try_from(num) {
                if let Some(desc) = knowledge::lookup_port(port, locale) {
                    return Some(markdown_hover(
                        format!("**`Port {port}`**\n\n{desc}"),
                        Some(range),
                    ));
                }
            }
        }
    }

    if let Some(mut md) = knowledge::hover_doc(&word, locale) {
        if let Some((desc, flags)) = instr_info::lookup(&word, locale) {
            if !desc.is_empty() {
                md = md.split("\n\n").next().unwrap_or_default().to_string() + "\n\n" + desc;
            }
            md.push_str("\n\n");
            md.push_str(&flags);
        }
        return Some(markdown_hover(md, Some(range)));
    }

    let tr = locale == Locale::Tr;
    let asm = doc.assembly();
    if let Some(sym) = asm
        .symbols
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(&word))
    {
        let [addr, size, value, line] = if tr {
            ["Adres", "Boyut", "Değer", "Tanımlandığı satır"]
        } else {
            ["Address", "Size", "Value", "Defined at line"]
        };
        let mut md = format!("**`{word}`** *({})*\n\n", sym.kind);
        if sym.kind != "equ" {
            md.push_str(&format!(
                "- **{addr}:** `{:04X}:{:04X}` (`0x{:05X}`)\n- **{size}:** {} byte\n",
                sym.segment, sym.offset, sym.phys_addr, sym.size
            ));
        }
        if let Some(val) = sym.value {
            md.push_str(&format!("- **{value}:** `{val}` (`0x{val:X}`)\n"));
        }
        md.push_str(&format!("- **{line}:** {}", sym.line));
        return Some(markdown_hover(md, Some(range)));
    }

    let sym = asm_scan::scan(&text).into_iter().find(|s| s.name.eq_ignore_ascii_case(&word))?;
    let at = if tr { "Tanımlandığı satır" } else { "Defined at line" };
    let md = format!("**`{word}`** *({})*\n\n- **{at}:** {}", sym.kind.name(), sym.line + 1);
    Some(markdown_hover(md, Some(range)))
}

fn markdown_hover(value: String, range: Option<Range>) -> Hover {
    Hover {
        contents: HoverContents::Markup(MarkupContent {
            kind: MarkupKind::Markdown,
            value,
        }),
        range,
    }
}

pub fn completion(
    doc: &mut Document,
    pos: Position,
    encoding: PositionEncoding,
    locale: Locale,
) -> Vec<CompletionItem> {
    let text = doc.text.clone();
    let offset = position_to_offset(&text, pos, encoding);
    let line = line_at_offset(&text, offset);
    let col = offset_in_line(&text, offset).min(line.len());
    if is_inside_comment_or_string(line, col) {
        return Vec::new();
    }
    let before = line[..col].to_ascii_uppercase();
    // The statement after `label:`, as its first word and, once a space follows it, the rest.
    let stmt = match before.split_once(':') {
        Some((l, r)) if l.trim().chars().all(asm_scan::is_ident) => r,
        _ => &before,
    }
    .trim_start();
    let (first, rest) = match stmt.split_once(char::is_whitespace) {
        Some((f, r)) => (f, Some(r)),
        None => (stmt, None),
    };

    // Context 1: after INT
    if first == "INT" && rest.is_some() {
        return INTERRUPTS
            .iter()
            .map(|i| CompletionItem {
                label: i.label.to_string(),
                kind: Some(CompletionItemKind::CONSTANT),
                detail: Some(match locale {
                    Locale::En => i.en.to_string(),
                    Locale::Tr => i.tr.to_string(),
                }),
                ..Default::default()
            })
            .collect();
    }

    // Context 2: after MOV AH,
    if first == "MOV" && rest.and_then(|r| r.split_once(',')).is_some_and(|(dst, _)| dst.trim() == "AH") {
        return INT21H_FUNCTIONS
            .iter()
            .map(|f| CompletionItem {
                label: f.code.to_string(),
                kind: Some(CompletionItemKind::ENUM_MEMBER),
                detail: Some(match locale {
                    Locale::En => f.en.to_string(),
                    Locale::Tr => f.tr.to_string(),
                }),
                ..Default::default()
            })
            .collect();
    }

    // Context 3: after IN / OUT port
    if rest.is_some_and(|r| (first == "OUT" && !r.contains(',')) || (first == "IN" && r.contains(','))) {
        return VIRTUAL_PORTS
            .iter()
            .map(|p| CompletionItem {
                label: p.port.to_string(),
                kind: Some(CompletionItemKind::CONSTANT),
                detail: Some(match locale {
                    Locale::En => p.en.to_string(),
                    Locale::Tr => p.tr.to_string(),
                }),
                ..Default::default()
            })
            .collect();
    }

    let mut items = Vec::new();

    // `mov ax, |`: an operand. `count |`: only a directive can follow an unknown first word.
    let prefix = matches!(first, "LOCK" | "REP" | "REPE" | "REPZ" | "REPNE" | "REPNZ");
    let operand = rest.is_some() && !prefix;

    // User symbols, spelled as in the source
    let addresses: HashMap<String, String> = doc
        .assembly()
        .symbols
        .iter()
        .map(|s| (s.name.to_ascii_uppercase(), format!("{:04X}:{:04X}", s.segment, s.offset)))
        .collect();
    for sym in asm_scan::scan(&text) {
        if items.iter().any(|i: &CompletionItem| i.label.eq_ignore_ascii_case(&sym.name)) {
            continue;
        }
        let kind = match sym.kind {
            SymKind::Proc | SymKind::Macro => CompletionItemKind::FUNCTION,
            SymKind::Const => CompletionItemKind::CONSTANT,
            SymKind::Data => CompletionItemKind::VARIABLE,
            SymKind::Segment => CompletionItemKind::MODULE,
            SymKind::Label => CompletionItemKind::REFERENCE,
        };
        let detail = match addresses.get(&sym.name.to_ascii_uppercase()) {
            Some(a) if sym.kind != SymKind::Const => format!("{} ({a})", sym.kind.name()),
            _ => sym.kind.name().to_string(),
        };
        items.push(CompletionItem {
            label: sym.name,
            kind: Some(kind),
            detail: Some(detail),
            ..Default::default()
        });
    }

    let [instruction, register, directive, macro_] = match locale {
        Locale::En => ["8086 instruction", "8086 register", "Assembler directive", "emu8086.inc macro"],
        Locale::Tr => ["8086 komutu", "8086 yazmacı", "Derleyici yönergesi", "emu8086.inc makrosu"],
    };
    if !operand {
        items.extend(INSTRUCTIONS.iter().map(|kw| keyword(kw, CompletionItemKind::KEYWORD, instruction)));
    }
    if operand {
        items.extend(REGISTERS.iter().map(|r| keyword(r, CompletionItemKind::VARIABLE, register)));
    }
    let in_instruction = operand && knowledge::is_instruction(first);
    for dir in DIRECTIVES {
        let operand_word = matches!(*dir, "OFFSET" | "PTR" | "BYTE" | "WORD" | "DWORD" | "NEAR" | "FAR" | "SHORT");
        if !in_instruction || operand_word {
            items.push(keyword(dir, CompletionItemKind::KEYWORD, directive));
        }
    }
    if !operand {
        items.extend(MACROS.iter().map(|m| keyword(m, CompletionItemKind::FUNCTION, macro_)));
    }

    items
}

fn keyword(label: &str, kind: CompletionItemKind, detail: &str) -> CompletionItem {
    CompletionItem {
        label: label.to_string(),
        kind: Some(kind),
        detail: Some(detail.to_string()),
        ..Default::default()
    }
}

pub fn goto_definition(
    doc: &mut Document,
    pos: Position,
    encoding: PositionEncoding,
) -> Option<GotoDefinitionResponse> {
    let text = doc.text.clone();
    let uri = doc.uri.clone();
    let offset = position_to_offset(&text, pos, encoding);
    let (word, _, _) = token_at_offset(&text, offset)?;

    if let Some(sym_line) = doc
        .assembly()
        .symbols
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(&word))
        .map(|s| s.line)
    {
        if let Some(range) = find_symbol_def_range_on_line(&text, sym_line.saturating_sub(1), &word, encoding) {
            return Some(GotoDefinitionResponse::Scalar(Location::new(uri, range)));
        }
    }

    if let Some(range) = find_definition_in_text(&text, &word, encoding) {
        return Some(GotoDefinitionResponse::Scalar(Location::new(uri, range)));
    }

    // Follow INCLUDE 'file.inc'
    if let Some(base_dir) = uri_to_path(&uri).and_then(|p| p.parent().map(PathBuf::from)) {
        for inc in extract_includes(&text) {
            let inc_path = base_dir.join(&inc);
            if let Ok(inc_text) = std::fs::read_to_string(&inc_path) {
                if let Some(range) = find_definition_in_text(&inc_text, &word, encoding) {
                    if let Some(inc_uri) = path_to_uri(&inc_path) {
                        return Some(GotoDefinitionResponse::Scalar(Location::new(inc_uri, range)));
                    }
                }
            }
        }
    }

    None
}

fn find_symbol_def_range_on_line(
    text: &str,
    line_idx: usize,
    name: &str,
    encoding: PositionEncoding,
) -> Option<Range> {
    let line = text.split('\n').nth(line_idx)?;
    let clean = line.strip_suffix('\r').unwrap_or(line);
    let col = find_word_ci(clean, name).unwrap_or(0);
    let start_col = byte_col_to_lsp_col(clean, col, encoding);
    let end_col = byte_col_to_lsp_col(clean, col + name.len(), encoding);
    Some(Range::new(
        Position::new(line_idx as u32, start_col),
        Position::new(line_idx as u32, end_col),
    ))
}

fn find_definition_in_text(
    text: &str,
    name: &str,
    encoding: PositionEncoding,
) -> Option<Range> {
    for (line_idx, raw_line) in text.split('\n').enumerate() {
        let line = strip_comment(raw_line.strip_suffix('\r').unwrap_or(raw_line)).trim_start();
        if line.is_empty() {
            continue;
        }
        // label:
        if let Some(colon_pos) = line.find(':') {
            let lbl = line[..colon_pos].trim();
            if lbl.eq_ignore_ascii_case(name) {
                return find_symbol_def_range_on_line(text, line_idx, name, encoding);
            }
        }
        // name PROC / MACRO / EQU / DB / DW / DD / SEGMENT
        let mut parts = line.split_whitespace();
        if let (Some(first), Some(second)) = (parts.next(), parts.next()) {
            let second_up = second.to_ascii_uppercase();
            if first.eq_ignore_ascii_case(name)
                && matches!(
                    second_up.as_str(),
                    "PROC" | "MACRO" | "EQU" | "DB" | "DW" | "DD" | "SEGMENT"
                )
            {
                return find_symbol_def_range_on_line(text, line_idx, name, encoding);
            }
        }
    }
    None
}

fn extract_includes(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for raw_line in text.split('\n') {
        let line = strip_comment(raw_line.strip_suffix('\r').unwrap_or(raw_line)).trim();
        let up = line.to_ascii_uppercase();
        if let Some(rest_idx) = up.strip_prefix("INCLUDE").map(|r| line.len() - r.len()) {
            let arg = line[rest_idx..].trim();
            let trimmed = arg.trim_matches(|c| c == '\'' || c == '"' || c == ' ');
            if !trimmed.is_empty() {
                out.push(trimmed.to_string());
            }
        }
    }
    out
}

pub fn references(
    doc: &mut Document,
    pos: Position,
    encoding: PositionEncoding,
    include_decl: bool,
) -> Vec<Location> {
    let text = doc.text.clone();
    let uri = doc.uri.clone();
    let offset = position_to_offset(&text, pos, encoding);
    let Some((word, _, _)) = token_at_offset(&text, offset) else {
        return Vec::new();
    };

    let decl_line = if include_decl {
        None
    } else {
        doc.assembly()
            .symbols
            .iter()
            .find(|s| s.name.eq_ignore_ascii_case(&word))
            .map(|s| s.line.saturating_sub(1))
    };

    collect_word_occurrences(&text, &word, encoding)
        .into_iter()
        .filter(|r| decl_line.is_none_or(|dl| r.start.line as usize != dl))
        .map(|r| Location::new(uri.clone(), r))
        .collect()
}

#[allow(deprecated)]
pub fn document_symbols(doc: &mut Document, encoding: PositionEncoding) -> DocumentSymbolResponse {
    let text = doc.text.clone();
    let uri = doc.uri.clone();
    let scanned = asm_scan::scan(&text);
    let mut syms = Vec::new();

    for sym in &scanned {
        let range = find_symbol_def_range_on_line(&text, sym.line, &sym.name, encoding)
            .unwrap_or_else(|| Range::new(Position::new(sym.line as u32, 0), Position::new(sym.line as u32, 0)));
        let kind = match sym.kind {
            SymKind::Proc | SymKind::Macro => SymbolKind::FUNCTION,
            SymKind::Const => SymbolKind::CONSTANT,
            SymKind::Data => SymbolKind::VARIABLE,
            SymKind::Segment => SymbolKind::NAMESPACE,
            SymKind::Label => SymbolKind::KEY,
        };
        let container = scanned.iter().rev().find(|s| s.line < sym.line && s.end > sym.line);
        syms.push(SymbolInformation {
            name: sym.name.clone(),
            kind,
            tags: None,
            deprecated: None,
            location: Location::new(uri.clone(), range),
            container_name: container.map(|c| c.name.clone()),
        });
    }

    DocumentSymbolResponse::Flat(syms)
}

pub fn prepare_rename(
    doc: &Document,
    pos: Position,
    encoding: PositionEncoding,
) -> Option<PrepareRenameResponse> {
    let offset = position_to_offset(&doc.text, pos, encoding);
    let line = line_at_offset(&doc.text, offset);
    if is_inside_comment_or_string(line, offset_in_line(&doc.text, offset)) {
        return None;
    }
    let (word, start, end) = token_at_offset(&doc.text, offset)?;
    if knowledge::is_reserved(&word) || parse_asm_number(&word).is_some() {
        return None;
    }
    Some(PrepareRenameResponse::Range(make_range(
        &doc.text,
        start,
        end,
        encoding,
    )))
}

pub fn rename(
    doc: &Document,
    pos: Position,
    new_name: String,
    encoding: PositionEncoding,
) -> Option<WorkspaceEdit> {
    let offset = position_to_offset(&doc.text, pos, encoding);
    let line = line_at_offset(&doc.text, offset);
    if is_inside_comment_or_string(line, offset_in_line(&doc.text, offset)) {
        return None;
    }
    let (word, _, _) = token_at_offset(&doc.text, offset)?;
    if knowledge::is_reserved(&word) || parse_asm_number(&word).is_some() {
        return None;
    }

    let edits: Vec<TextEdit> = collect_word_occurrences(&doc.text, &word, encoding)
        .into_iter()
        .map(|range| TextEdit {
            range,
            new_text: new_name.clone(),
        })
        .collect();

    let mut changes = HashMap::new();
    changes.insert(doc.uri.clone(), edits);
    Some(WorkspaceEdit {
        changes: Some(changes),
        document_changes: None,
        change_annotations: None,
    })
}

pub fn inlay_hints(
    doc: &Document,
    range: Range,
    encoding: PositionEncoding,
    locale: Locale,
) -> Vec<InlayHint> {
    let mut hints = Vec::new();
    let start_line = range.start.line as usize;
    let end_line = range.end.line as usize;

    for (line_idx, raw_line) in doc.text.split('\n').enumerate() {
        if line_idx < start_line || line_idx > end_line {
            continue;
        }
        let clean = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let code = strip_comment(clean);
        let trimmed = code.trim();
        if trimmed.is_empty() {
            continue;
        }
        let up = trimmed.to_ascii_uppercase();
        let end_col = byte_col_to_lsp_col(clean, clean.len(), encoding);
        let pos = Position::new(line_idx as u32, end_col);

        if let Some(rest) = up.strip_prefix("INT ") {
            let num_str = rest.trim().split_whitespace().next().unwrap_or("");
            if let Some(num) = parse_asm_number(num_str).and_then(|v| u8::try_from(v).ok()) {
                if let Some(desc) = knowledge::lookup_interrupt(num, locale) {
                    hints.push(make_inlay_hint(pos, format!(" ; {desc}")));
                }
            }
        } else if up.starts_with("OUT ") || up.starts_with("IN ") {
            let parts: Vec<&str> = up.split(&[' ', ',', '\t'][..]).filter(|s| !s.is_empty()).collect();
            for part in parts.iter().skip(1) {
                if let Some(port) = parse_asm_number(part).and_then(|v| u16::try_from(v).ok()) {
                    if let Some(desc) = knowledge::lookup_port(port, locale) {
                        hints.push(make_inlay_hint(pos, format!(" ; {desc}")));
                        break;
                    }
                }
            }
        } else if up.starts_with("MOV ") && up.contains("AH") && up.contains(',') {
            if let Some((_, rhs)) = up.split_once(',') {
                let imm = rhs.trim().split_whitespace().next().unwrap_or("");
                if let Some(ah) = parse_asm_number(imm).and_then(|v| u8::try_from(v).ok()) {
                    if let Some(desc) = knowledge::lookup_int21h(ah, locale) {
                        hints.push(make_inlay_hint(pos, format!(" ; INT 21h: {desc}")));
                    }
                }
            }
        }
    }

    hints
}

fn make_inlay_hint(position: Position, label: String) -> InlayHint {
    InlayHint {
        position,
        label: InlayHintLabel::String(label),
        kind: Some(InlayHintKind::TYPE),
        text_edits: None,
        tooltip: None,
        padding_left: Some(true),
        padding_right: Some(false),
        data: None,
    }
}

pub fn folding_ranges(doc: &Document) -> Vec<FoldingRange> {
    asm_scan::folds(&doc.text)
        .into_iter()
        .map(|(start, end)| make_fold(start as u32, end as u32))
        .collect()
}

fn make_fold(start_line: u32, end_line: u32) -> FoldingRange {
    FoldingRange {
        start_line,
        start_character: None,
        end_line,
        end_character: None,
        kind: Some(FoldingRangeKind::Region),
        collapsed_text: None,
    }
}

pub fn code_actions(doc: &Document, range: Range, encoding: PositionEncoding) -> Vec<CodeActionOrCommand> {
    let mut actions = Vec::new();
    let lines: Vec<&str> = doc.text.split('\n').map(|l| l.strip_suffix('\r').unwrap_or(l)).collect();
    // Code without comments and strings, upper case, split into words.
    let words: Vec<Vec<String>> = lines.iter().map(|l| code_words(l)).collect();
    let has = |w: &str| words.iter().flatten().any(|x| x == w);
    let eol = if doc.text.contains("\r\n") { "\r\n" } else { "\n" };
    let lower = {
        let letters = |f: fn(&u8) -> bool| lines.iter().flat_map(|l| strip_comment(l).bytes()).filter(f).count();
        letters(u8::is_ascii_lowercase) > letters(u8::is_ascii_uppercase)
    };
    let style = |s: &str| if lower { s.to_ascii_lowercase() } else { s.to_string() };
    let end_of = |l: usize| Position::new(l as u32, byte_col_to_lsp_col(lines[l], lines[l].len(), encoding));
    let mut add = |title: String, at: Position, text: String| {
        let edit = TextEdit { range: Range::new(at, at), new_text: text };
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title,
            kind: Some(CodeActionKind::QUICKFIX),
            edit: Some(WorkspaceEdit {
                changes: Some(HashMap::from([(doc.uri.clone(), vec![edit])])),
                ..Default::default()
            }),
            ..Default::default()
        }));
    };

    // Operand size of `[bx]`, on the lines asked about
    let last = (range.end.line as usize).min(lines.len().saturating_sub(1));
    for l in (range.start.line as usize)..=last {
        if let Some((col, byte_fits)) = unsized_memory_operand(lines[l]) {
            let at = Position::new(l as u32, byte_col_to_lsp_col(lines[l], col, encoding));
            for size in ["BYTE PTR", "WORD PTR"].into_iter().skip(usize::from(!byte_fits)) {
                add(format!("Add {size}"), at, style(size) + " ");
            }
        }
    }

    // PROC around the cursor that runs into ENDP
    let syms = asm_scan::scan(&doc.text);
    let here = range.start.line as usize;
    for p in syms.iter().filter(|s| s.kind == SymKind::Proc && s.end > s.line && s.line <= here && here <= s.end) {
        if let Some(l) = last_open_instruction(&words, p.line + 1, p.end) {
            add(format!("Insert RET at the end of {}", p.name), end_of(l), format!("{eol}{}", style("RET")));
        }
    }

    // A .COM program: no segments and no other output format
    let com = !has("SEGMENT") && !has(".MODEL") && !["MAKE_EXE", "MAKE_BIN", "MAKE_BOOT"].iter().any(|m| has(m));
    if com && words.iter().any(|w| w.iter().any(|x| knowledge::is_instruction(x))) {
        if !has("ORG") {
            let header = |l: &&str| l.trim_start().starts_with('#') || code_words(l).first().is_some_and(|w| w == "NAME");
            let at = lines.iter().rposition(|l| header(&l)).map_or(0, |i| i + 1);
            if at < lines.len() {
                add("Insert ORG 100h".into(), Position::new(at as u32, 0), format!("{} 100h{eol}", style("ORG")));
            }
        }
        let main_end = syms
            .iter()
            .find(|s| s.kind == SymKind::Proc && s.end > s.line)
            .map(|s| s.line)
            .into_iter()
            .chain(words.iter().position(|w| w.first().is_some_and(|x| x == "END")))
            .min()
            .unwrap_or(lines.len());
        if let Some(l) = last_open_instruction(&words, 0, main_end) {
            add("Insert RET at the end of the program".into(), end_of(l), format!("{eol}{}", style("RET")));
        }
    }

    for mac in ["GET_STRING", "PRINT_STRING", "CLEAR_SCREEN", "SCAN_NUM", "PRINT_NUM", "PRINT_NUM_UNS"] {
        let def = format!("DEFINE_{mac}");
        if has(mac) && !has(&def) {
            let (at, text) = match words.iter().position(|w| w.first().is_some_and(|x| x == "END")) {
                Some(l) => (Position::new(l as u32, 0), format!("{def}{eol}")),
                None => (end_of(lines.len() - 1), format!("{eol}{def}{eol}")),
            };
            add(format!("Insert {def}"), at, text);
        }
    }

    actions
}

/// Words of a line in upper case, without comments and strings.
fn code_words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut quote = None;
    let mut cur = String::new();
    for c in line.chars().chain([' ']) {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if asm_scan::is_ident(c) => cur.push(c.to_ascii_uppercase()),
            None => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                match c {
                    ';' => break,
                    '\'' | '"' => quote = Some(c),
                    _ => {}
                }
            }
        }
    }
    out
}

/// The last instruction in `from..to` when execution would run past it.
fn last_open_instruction(words: &[Vec<String>], from: usize, to: usize) -> Option<usize> {
    // `name db ..` is data even when a word in it looks like an instruction.
    let data = |w: &Vec<String>| w.iter().take(2).any(|x| matches!(x.as_str(), "DB" | "DW" | "DD" | "EQU" | "MACRO"));
    let code = |l: &usize| !data(&words[*l]) && words[*l].iter().any(|x| knowledge::is_instruction(x) || knowledge::is_macro(x));
    let l = (from..to.min(words.len())).rev().find(code)?;
    let w = &words[l];
    let ends = w.iter().any(|x| matches!(x.as_str(), "RET" | "RETF" | "IRET" | "HLT" | "JMP"));
    let int = |n: u32| w.iter().position(|x| x == "INT").and_then(|i| w.get(i + 1)).and_then(|x| parse_asm_number(x)) == Some(n);
    // INT 21h ends the program when AH=4Ch was set just before it.
    let exit = int(0x21)
        && words[l.saturating_sub(4).max(from)..l]
            .iter()
            .any(|w| w.iter().any(|x| matches!(parse_asm_number(x), Some(0x4C | 0x4C00..=0x4CFF))));
    (!ends && !int(0x20) && !exit).then_some(l)
}

/// Column of a memory operand such as `[bx]` whose size nothing on the line gives, and whether a
/// byte can hold the immediate used with it.
fn unsized_memory_operand(line: &str) -> Option<(usize, bool)> {
    let code = strip_comment(line);
    let mnemonic = code_words(code).into_iter().find(|w| knowledge::is_instruction(w))?;
    let after = find_word_ci(code, &mnemonic)? + mnemonic.len();
    let (first, second) = match code[after..].split_once(',') {
        Some((a, b)) => (a, Some(b.trim())),
        None => (&code[after..], None),
    };
    let col = after + first.len() - first.trim_start().len();
    let operand = first.trim();
    let segment = operand.get(..2).is_some_and(|s| knowledge::is_register(s)) && operand[2..].trim_start().starts_with(':');
    if !(operand.starts_with('[') || segment) {
        return None;
    }
    match (mnemonic.as_str(), second) {
        ("INC" | "DEC" | "NEG" | "NOT" | "MUL" | "IMUL" | "DIV" | "IDIV", None) => Some((col, true)),
        ("SHL" | "SAL" | "SHR" | "SAR" | "ROL" | "ROR" | "RCL" | "RCR", Some(_)) => Some((col, true)),
        ("MOV" | "ADD" | "ADC" | "SUB" | "SBB" | "CMP" | "AND" | "OR" | "XOR" | "TEST", Some(src)) => {
            let quoted = src.starts_with(['\'', '"']);
            let number = src.trim_start_matches('-');
            (quoted || number.starts_with(|c: char| c.is_ascii_digit()))
                .then(|| (col, quoted || parse_asm_number(number).is_none_or(|n| n <= 0xFF)))
        }
        _ => None,
    }
}

// --- Helpers ---

fn collect_word_occurrences(
    text: &str,
    word: &str,
    encoding: PositionEncoding,
) -> Vec<Range> {
    let mut ranges = Vec::new();
    for (line_idx, raw_line) in text.split('\n').enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let bytes = line.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            let b = bytes[i];
            if b == b';' {
                break;
            }
            if b == b'\'' || b == b'"' {
                let q = b;
                i += 1;
                while i < bytes.len() && bytes[i] != q {
                    i += 1;
                }
                if i < bytes.len() {
                    i += 1;
                }
                continue;
            }
            if is_ident_start(b) {
                let start = i;
                while i < bytes.len() && is_ident_continue(bytes[i]) {
                    i += 1;
                }
                if line[start..i].eq_ignore_ascii_case(word) {
                    let s_col = byte_col_to_lsp_col(line, start, encoding);
                    let e_col = byte_col_to_lsp_col(line, i, encoding);
                    ranges.push(Range::new(
                        Position::new(line_idx as u32, s_col),
                        Position::new(line_idx as u32, e_col),
                    ));
                }
                continue;
            }
            i += 1;
        }
    }
    ranges
}

fn token_at_offset(text: &str, offset: usize) -> Option<(String, usize, usize)> {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return None;
    }
    let mut idx = offset.min(bytes.len());
    if idx == bytes.len() || !is_ident_continue(bytes[idx]) {
        if idx > 0 && is_ident_continue(bytes[idx - 1]) {
            idx -= 1;
        } else {
            return None;
        }
    }
    let mut start = idx;
    while start > 0 && is_ident_continue(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = idx + 1;
    while end < bytes.len() && is_ident_continue(bytes[end]) {
        end += 1;
    }
    Some((text[start..end].to_string(), start, end))
}

fn line_at_offset(text: &str, offset: usize) -> &str {
    let clamped = offset.min(text.len());
    let start = text[..clamped].rfind('\n').map(|i| i + 1).unwrap_or(0);
    let end = text[clamped..]
        .find('\n')
        .map(|i| clamped + i)
        .unwrap_or(text.len());
    let s = &text[start..end];
    s.strip_suffix('\r').unwrap_or(s)
}

fn offset_in_line(text: &str, offset: usize) -> usize {
    let clamped = offset.min(text.len());
    let start = text[..clamped].rfind('\n').map(|i| i + 1).unwrap_or(0);
    clamped - start
}

fn is_inside_comment_or_string(line: &str, col: usize) -> bool {
    let bytes = line.as_bytes();
    let limit = col.min(bytes.len());
    let mut i = 0;
    let mut in_quote: Option<u8> = None;
    while i < limit {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == q {
                in_quote = None;
            }
        } else if b == b';' {
            return true;
        } else if b == b'\'' || b == b'"' {
            in_quote = Some(b);
        }
        i += 1;
    }
    in_quote.is_some()
}

fn strip_comment(line: &str) -> &str {
    let bytes = line.as_bytes();
    let mut i = 0;
    let mut in_quote: Option<u8> = None;
    while i < bytes.len() {
        let b = bytes[i];
        if let Some(q) = in_quote {
            if b == q {
                in_quote = None;
            }
        } else if b == b';' {
            return &line[..i];
        } else if b == b'\'' || b == b'"' {
            in_quote = Some(b);
        }
        i += 1;
    }
    line
}

fn find_word_ci(haystack: &str, needle: &str) -> Option<usize> {
    let bytes = haystack.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if is_ident_start(bytes[i]) {
            let start = i;
            while i < bytes.len() && is_ident_continue(bytes[i]) {
                i += 1;
            }
            if haystack[start..i].eq_ignore_ascii_case(needle) {
                return Some(start);
            }
        } else {
            i += 1;
        }
    }
    None
}

fn is_ident_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b'.' || b == b'@' || b == b'$'
}

fn is_ident_continue(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b == b'_' || b == b'.' || b == b'@' || b == b'$'
}

pub fn parse_asm_number(s: &str) -> Option<u32> {
    let up = s.trim().to_ascii_uppercase();
    if up.is_empty() {
        return None;
    }
    if let Some(hex) = up.strip_prefix("0X") {
        return u32::from_str_radix(hex, 16).ok();
    }
    if let Some(hex) = up.strip_suffix('H') {
        return u32::from_str_radix(hex, 16).ok();
    }
    if let Some(bin) = up.strip_suffix('B') {
        if bin.chars().all(|c| c == '0' || c == '1') {
            return u32::from_str_radix(bin, 2).ok();
        }
    }
    up.parse::<u32>().ok()
}

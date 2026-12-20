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

use crate::document::{
    byte_col_to_lsp_col, make_range, path_to_uri, position_to_offset, uri_to_path, Document,
    PositionEncoding,
};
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
];

const TOK_KEYWORD: u32 = 0;
const TOK_VARIABLE: u32 = 1;
const TOK_MACRO: u32 = 2;
const TOK_NUMBER: u32 = 3;
const TOK_STRING: u32 = 4;
const TOK_COMMENT: u32 = 5;
const TOK_FUNCTION: u32 = 6;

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
                source: Some("emu8086-lsp".to_string()),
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

    for (line_idx, raw_line) in doc.text.split('\n').enumerate() {
        let line = raw_line.strip_suffix('\r').unwrap_or(raw_line);
        let spans = lex_line_tokens(line);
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

fn lex_line_tokens(line: &str) -> Vec<(usize, usize, u32)> {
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
            } else if bytes.get(i) == Some(&b':') {
                TOK_FUNCTION
            } else {
                TOK_FUNCTION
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

    if let Some(md) = knowledge::hover_doc(&word, locale) {
        return Some(markdown_hover(md, Some(range)));
    }

    let asm = doc.assembly();
    if let Some(sym) = asm
        .symbols
        .iter()
        .find(|s| s.name.eq_ignore_ascii_case(&word))
    {
        let mut md = format!("**`{}`** *({})*\n\n", sym.name, sym.kind);
        md.push_str(&format!(
            "- **Address:** `{:04X}:{:04X}` (phys `0x{:05X}`)\n",
            sym.segment, sym.offset, sym.phys_addr
        ));
        md.push_str(&format!("- **Size:** {} byte(s)\n", sym.size));
        if let Some(val) = sym.value {
            md.push_str(&format!("- **Value:** `{val}` (`0x{val:X}`)\n"));
        }
        md.push_str(&format!("- **Defined at line:** {}", sym.line));
        return Some(markdown_hover(md, Some(range)));
    }

    None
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
    let before = strip_comment(&line[..col]).trim_end().to_ascii_uppercase();

    // Context 1: after INT
    if before.ends_with("INT") || before.contains("INT ") && ends_with_partial_after(&before, "INT ") {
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
    if before.contains("MOV AH,") || before.contains("MOV AH ,") {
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
    if before.ends_with("OUT")
        || (before.contains("OUT ") && !before.contains(','))
        || (before.contains("IN ") && before.contains(','))
    {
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

    // User symbols
    let asm = doc.assembly();
    for sym in &asm.symbols {
        let kind = match sym.kind.as_str() {
            "proc" => CompletionItemKind::FUNCTION,
            "equ" => CompletionItemKind::CONSTANT,
            "var" => CompletionItemKind::VARIABLE,
            "segment" => CompletionItemKind::MODULE,
            _ => CompletionItemKind::REFERENCE,
        };
        items.push(CompletionItem {
            label: sym.name.clone(),
            kind: Some(kind),
            detail: Some(format!("{} ({:04X}:{:04X})", sym.kind, sym.segment, sym.offset)),
            ..Default::default()
        });
    }

    for &kw in INSTRUCTIONS {
        items.push(CompletionItem {
            label: kw.to_string(),
            kind: Some(CompletionItemKind::KEYWORD),
            detail: Some("8086 instruction".to_string()),
            ..Default::default()
        });
    }
    for &reg in REGISTERS {
        items.push(CompletionItem {
            label: reg.to_string(),
            kind: Some(CompletionItemKind::VARIABLE),
            detail: Some("8086 register".to_string()),
            ..Default::default()
        });
    }
    for &dir in DIRECTIVES {
        items.push(CompletionItem {
            label: dir.to_string(),
            kind: Some(CompletionItemKind::KEYWORD),
            detail: Some("Assembler directive".to_string()),
            ..Default::default()
        });
    }
    for &mac in MACROS {
        items.push(CompletionItem {
            label: mac.to_string(),
            kind: Some(CompletionItemKind::FUNCTION),
            detail: Some("emu8086.inc macro".to_string()),
            ..Default::default()
        });
    }

    items
}

fn ends_with_partial_after(upper_before: &str, prefix: &str) -> bool {
    if let Some(idx) = upper_before.rfind(prefix) {
        let tail = &upper_before[idx + prefix.len()..];
        !tail.contains(' ') && !tail.contains(',')
    } else {
        false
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
    let asm = doc.assembly();
    let mut syms = Vec::new();

    for sym in &asm.symbols {
        let line_idx = sym.line.saturating_sub(1);
        let range = find_symbol_def_range_on_line(&text, line_idx, &sym.name, encoding)
            .unwrap_or_else(|| Range::new(Position::new(line_idx as u32, 0), Position::new(line_idx as u32, 0)));
        let kind = match sym.kind.as_str() {
            "proc" => SymbolKind::FUNCTION,
            "equ" => SymbolKind::CONSTANT,
            "var" => SymbolKind::VARIABLE,
            "segment" => SymbolKind::NAMESPACE,
            _ => SymbolKind::KEY,
        };
        syms.push(SymbolInformation {
            name: sym.name.clone(),
            kind,
            tags: None,
            deprecated: None,
            location: Location::new(uri.clone(), range),
            container_name: if sym.segment_name.is_empty() {
                None
            } else {
                Some(sym.segment_name.clone())
            },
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
    let mut ranges = Vec::new();
    let mut stack: Vec<(&'static str, u32)> = Vec::new();

    for (line_idx, raw_line) in doc.text.split('\n').enumerate() {
        let code = strip_comment(raw_line.strip_suffix('\r').unwrap_or(raw_line))
            .trim()
            .to_ascii_uppercase();
        if code.is_empty() {
            continue;
        }
        let tokens: Vec<&str> = code.split_whitespace().collect();
        if tokens.iter().any(|&t| t == "PROC") {
            stack.push(("PROC", line_idx as u32));
        } else if tokens.iter().any(|&t| t == "MACRO") {
            stack.push(("MACRO", line_idx as u32));
        } else if tokens.iter().any(|&t| t == "SEGMENT") {
            stack.push(("SEGMENT", line_idx as u32));
        } else if tokens.iter().any(|&t| t == "ENDP") {
            if let Some(pos) = stack.iter().rposition(|(k, _)| *k == "PROC") {
                let (_, start) = stack.remove(pos);
                ranges.push(make_fold(start, line_idx as u32));
            }
        } else if tokens.iter().any(|&t| t == "ENDM") {
            if let Some(pos) = stack.iter().rposition(|(k, _)| *k == "MACRO") {
                let (_, start) = stack.remove(pos);
                ranges.push(make_fold(start, line_idx as u32));
            }
        } else if tokens.iter().any(|&t| t == "ENDS") {
            if let Some(pos) = stack.iter().rposition(|(k, _)| *k == "SEGMENT") {
                let (_, start) = stack.remove(pos);
                ranges.push(make_fold(start, line_idx as u32));
            }
        }
    }

    ranges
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

pub fn code_actions(
    doc: &Document,
    _range: Range,
    _encoding: PositionEncoding,
) -> Vec<CodeActionOrCommand> {
    let mut actions = Vec::new();
    let up = doc.text.to_ascii_uppercase();

    if !up.contains("ORG ") && !up.contains("SEGMENT") {
        let mut changes = HashMap::new();
        changes.insert(
            doc.uri.clone(),
            vec![TextEdit {
                range: Range::new(Position::new(0, 0), Position::new(0, 0)),
                new_text: "ORG 100h\n".to_string(),
            }],
        );
        actions.push(CodeActionOrCommand::CodeAction(CodeAction {
            title: "Insert ORG 100h".to_string(),
            kind: Some(CodeActionKind::QUICKFIX),
            diagnostics: None,
            edit: Some(WorkspaceEdit {
                changes: Some(changes),
                document_changes: None,
                change_annotations: None,
            }),
            command: None,
            is_preferred: Some(true),
            disabled: None,
            data: None,
        }));
    }

    let definable_macros = [
        "GET_STRING",
        "PRINT_STRING",
        "CLEAR_SCREEN",
        "SCAN_NUM",
        "PRINT_NUM",
        "PRINT_NUM_UNS",
    ];
    let lines: Vec<&str> = doc.text.split('\n').collect();
    let last_line = lines.len().saturating_sub(1) as u32;
    let last_col = lines.last().map(|l| l.len()).unwrap_or(0) as u32;

    for mac in definable_macros {
        let def = format!("DEFINE_{mac}");
        if up.contains(mac) && !up.contains(&def) {
            let mut changes = HashMap::new();
            changes.insert(
                doc.uri.clone(),
                vec![TextEdit {
                    range: Range::new(
                        Position::new(last_line, last_col),
                        Position::new(last_line, last_col),
                    ),
                    new_text: format!("\n{def}\n"),
                }],
            );
            actions.push(CodeActionOrCommand::CodeAction(CodeAction {
                title: format!("Insert {def}"),
                kind: Some(CodeActionKind::QUICKFIX),
                diagnostics: None,
                edit: Some(WorkspaceEdit {
                    changes: Some(changes),
                    document_changes: None,
                    change_annotations: None,
                }),
                command: None,
                is_preferred: Some(false),
                disabled: None,
                data: None,
            }));
        }
    }

    actions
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

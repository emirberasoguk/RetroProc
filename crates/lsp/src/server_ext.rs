//! Capabilities added on top of `server.rs`: linting, formatting, signature help, snippets and
//! workspace symbols.

use std::cell::RefCell;
use std::path::PathBuf;

use retroproc_core::{assist, format, lint, snippets};
use lsp_types::*;
use serde::de::DeserializeOwned;
use serde_json::Value;

use crate::analysis;
use crate::document::{
    byte_col_to_lsp_col, path_to_uri, position_to_offset, uri_to_path, Document, DocumentStore, PositionEncoding,
};
use crate::knowledge::Locale;

/// Files next to an open document that a symbol search reads at most.
const MAX_NEIGHBOURS: usize = 50;
const MAX_NEIGHBOUR_BYTES: u64 = 1 << 20;

thread_local! {
    /// Documents that were open at some time; the store cannot list its own.
    static SEEN: RefCell<Vec<Uri>> = const { RefCell::new(Vec::new()) };
}

pub fn extend_capabilities(caps: &mut ServerCapabilities) {
    caps.document_formatting_provider = Some(OneOf::Left(true));
    caps.document_range_formatting_provider = Some(OneOf::Left(true));
    caps.workspace_symbol_provider = Some(OneOf::Left(true));
    caps.signature_help_provider = Some(SignatureHelpOptions {
        trigger_characters: Some(vec![" ".into(), ",".into()]),
        retrigger_characters: None,
        work_done_progress_options: Default::default(),
    });
}

/// Handles a request `server.rs` does not know. `None` means the method is unknown here too.
pub fn handle(
    store: &mut DocumentStore,
    encoding: PositionEncoding,
    locale: Locale,
    method: &str,
    params: &Value,
) -> Option<Result<Value, String>> {
    Some(match method {
        "textDocument/formatting" => parse(params).and_then(|p: DocumentFormattingParams| {
            let edits = store.get(&p.text_document.uri).map(|d| format_edits(d, None, &p.options, encoding));
            to_value(edits)
        }),
        "textDocument/rangeFormatting" => parse(params).and_then(|p: DocumentRangeFormattingParams| {
            let edits = store.get(&p.text_document.uri).map(|d| format_edits(d, Some(p.range), &p.options, encoding));
            to_value(edits)
        }),
        "textDocument/signatureHelp" => parse(params).and_then(|p: SignatureHelpParams| {
            let at = p.text_document_position_params;
            let help = store.get(&at.text_document.uri).and_then(|d| signature_help(d, at.position, encoding, locale));
            to_value(help)
        }),
        "workspace/symbol" => {
            parse(params).and_then(|p: WorkspaceSymbolParams| to_value(workspace_symbols(store, &p.query, encoding)))
        }
        _ => return None,
    })
}

fn parse<T: DeserializeOwned>(params: &Value) -> Result<T, String> {
    serde_json::from_value(params.clone()).map_err(|e| e.to_string())
}

fn to_value(v: impl serde::Serialize) -> Result<Value, String> {
    serde_json::to_value(v).map_err(|e| e.to_string())
}

/// One edit per changed line, so that the cursor and marks on other lines stay where they are.
fn format_edits(
    doc: &Document,
    range: Option<Range>,
    options: &FormattingOptions,
    encoding: PositionEncoding,
) -> Vec<TextEdit> {
    let indent = (options.tab_size as usize).clamp(1, 16);
    // A selection keeps its lines; the whole document may also gain and lose some.
    let done: Vec<Vec<String>> = match range {
        None => format::tidy(&doc.text, indent),
        Some(_) => format::format(&doc.text, indent).split('\n').map(|l| vec![l.to_string()]).collect(),
    };
    let wanted = |i: usize| match range {
        None => true,
        // A selection that ends at the start of a line does not include that line.
        Some(r) => {
            let i = i as u32;
            i >= r.start.line && (i < r.end.line || (i == r.end.line && (r.end.character > 0 || r.start.line == i)))
        }
    };
    let end_of = |line: &str| {
        let line = line.strip_suffix('\r').unwrap_or(line);
        byte_col_to_lsp_col(line, line.len(), encoding)
    };
    let mut edits = Vec::new();
    let mut above: Option<&str> = None;
    let mut kept = false;
    for (i, (old, new)) in doc.text.split('\n').zip(&done).enumerate() {
        let line = i as u32;
        let new_text = new.join("\n");
        if new.is_empty() {
            // With the line break in front of it, or behind it at the top of the file.
            let range = match above.filter(|_| kept) {
                Some(a) => Range::new(Position::new(line - 1, end_of(a)), Position::new(line, end_of(old))),
                None => Range::new(Position::new(line, 0), Position::new(line + 1, 0)),
            };
            edits.push(TextEdit { range, new_text });
        } else if new_text != old && wanted(i) {
            let range = Range::new(Position::new(line, 0), Position::new(line, end_of(old)));
            edits.push(TextEdit { range, new_text: new_text.strip_suffix('\r').unwrap_or(&new_text).to_string() });
        }
        kept |= !new.is_empty();
        above = Some(old);
    }
    edits
}

fn line_before<'a>(text: &'a str, pos: Position, encoding: PositionEncoding) -> &'a str {
    let offset = position_to_offset(text, pos, encoding);
    &text[text[..offset].rfind('\n').map_or(0, |i| i + 1)..offset]
}

fn signature_help(doc: &Document, pos: Position, encoding: PositionEncoding, locale: Locale) -> Option<SignatureHelp> {
    let help = assist::signature_at(&doc.text, line_before(&doc.text, pos, encoding), locale)?;
    let signatures = (0..help.forms.len())
        .map(|i| SignatureInformation {
            label: help.forms[i].clone(),
            documentation: Some(Documentation::MarkupContent(MarkupContent {
                kind: MarkupKind::Markdown,
                value: help.doc.clone(),
            })),
            parameters: Some(
                help.params(i)
                    .into_iter()
                    .map(|(a, b)| ParameterInformation {
                        label: ParameterLabel::Simple(help.forms[i][a..b].to_string()),
                        documentation: None,
                    })
                    .collect(),
            ),
            active_parameter: None,
        })
        .collect();
    Some(SignatureHelp {
        signatures,
        active_signature: Some(help.active_form as u32),
        active_parameter: Some(help.active_param as u32),
    })
}

fn workspace_symbols(store: &mut DocumentStore, query: &str, encoding: PositionEncoding) -> Vec<SymbolInformation> {
    let query = query.to_ascii_uppercase();
    let mut out = Vec::new();
    let mut add = |doc: &mut Document| {
        if let DocumentSymbolResponse::Flat(list) = analysis::document_symbols(doc, encoding) {
            out.extend(list.into_iter().filter(|s| s.name.to_ascii_uppercase().contains(&query)));
        }
    };
    let open: Vec<Uri> = SEEN.with(|s| s.borrow().iter().filter(|u| store.get(u).is_some()).cloned().collect());
    for uri in &open {
        if let Some(doc) = store.get_mut(uri) {
            add(doc);
        }
    }
    for path in neighbours(&open) {
        if let (Some(uri), Ok(bytes)) = (path_to_uri(&path), std::fs::read(&path)) {
            add(&mut Document::new(uri, 0, String::from_utf8_lossy(&bytes).into_owned()));
        }
    }
    out
}

/// Assembly files in the folders of the open documents that are not open themselves.
fn neighbours(open: &[Uri]) -> Vec<PathBuf> {
    let open: Vec<PathBuf> = open.iter().filter_map(uri_to_path).collect();
    let mut dirs: Vec<_> = open.iter().filter_map(|p| p.parent()).collect();
    dirs.sort();
    dirs.dedup();
    let mut files: Vec<PathBuf> = dirs
        .into_iter()
        .filter_map(|d| std::fs::read_dir(d).ok())
        .flatten()
        .flatten()
        .filter(|e| e.metadata().is_ok_and(|m| m.is_file() && m.len() <= MAX_NEIGHBOUR_BYTES))
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("asm")) && !open.contains(p))
        .collect();
    files.sort();
    files.truncate(MAX_NEIGHBOURS);
    files
}

pub fn extra_diagnostics(doc: &mut Document, encoding: PositionEncoding) -> Vec<Diagnostic> {
    SEEN.with(|s| {
        let mut s = s.borrow_mut();
        if !s.contains(&doc.uri) {
            s.push(doc.uri.clone());
        }
    });
    let asm = doc.assembly().clone();
    let found = lint::lint(&doc.text, &asm);
    let lines: Vec<&str> = doc.text.lines().collect();
    found
        .into_iter()
        .filter_map(|l| {
            let text = lines.get(l.line.checked_sub(1)?)?;
            let code = retroproc_core::assembler::lexer::strip_comments(text).trim_end();
            let start = code.len() - code.trim_start().len();
            let line = l.line as u32 - 1;
            let at = |col| Position::new(line, byte_col_to_lsp_col(text, col, encoding));
            Some(Diagnostic {
                range: Range::new(at(start), at(code.len())),
                severity: Some(DiagnosticSeverity::WARNING),
                code: Some(NumberOrString::String(l.code.to_string())),
                source: Some("retroproc-lsp".to_string()),
                message: l.message(),
                tags: (l.code == "unreachable").then(|| vec![DiagnosticTag::UNNECESSARY]),
                ..Default::default()
            })
        })
        .collect()
}

/// Snippets, when the line holds nothing but the start of their word. They are sent as plain
/// text with the sample values filled in: whether the client knows snippet syntax is not passed on.
pub fn extra_completions(
    doc: &mut Document,
    pos: Position,
    encoding: PositionEncoding,
    _locale: Locale,
) -> Vec<CompletionItem> {
    let typed = line_before(&doc.text, pos, encoding).trim_start();
    if typed.len() < 2 {
        return Vec::new();
    }
    snippets::matching(typed)
        .map(|s| CompletionItem {
            label: s.prefix.to_string(),
            kind: Some(CompletionItemKind::SNIPPET),
            detail: Some(retroproc_core::i18n::t(s.title).into_owned()),
            insert_text: Some(snippets::expand(s.body).0),
            insert_text_format: Some(InsertTextFormat::PLAIN_TEXT),
            insert_text_mode: Some(InsertTextMode::AS_IS),
            // Behind the instruction of the same name.
            sort_text: Some(format!("~{}", s.prefix)),
            ..Default::default()
        })
        .collect()
}

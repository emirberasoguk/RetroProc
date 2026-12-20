//! Capabilities added on top of `server.rs`: linting, formatting, signature help, snippets and
//! workspace symbols.

use lsp_types::{CompletionItem, Diagnostic, Position, ServerCapabilities};
use serde_json::Value;

use crate::document::{Document, DocumentStore, PositionEncoding};
use crate::knowledge::Locale;

pub fn extend_capabilities(_caps: &mut ServerCapabilities) {}

/// Handles a request `server.rs` does not know. `None` means the method is unknown here too.
pub fn handle(
    _store: &mut DocumentStore,
    _encoding: PositionEncoding,
    _locale: Locale,
    _method: &str,
    _params: &Value,
) -> Option<Result<Value, String>> {
    None
}

pub fn extra_diagnostics(_doc: &mut Document, _encoding: PositionEncoding) -> Vec<Diagnostic> {
    Vec::new()
}

pub fn extra_completions(
    _doc: &mut Document,
    _pos: Position,
    _encoding: PositionEncoding,
    _locale: Locale,
) -> Vec<CompletionItem> {
    Vec::new()
}

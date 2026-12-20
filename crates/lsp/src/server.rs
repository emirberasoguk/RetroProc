use std::collections::VecDeque;
use std::error::Error;
use std::sync::mpsc;

use lsp_server::{Connection, ErrorCode, Message, Notification, Request, RequestId, Response};
use lsp_types::{
    notification::{
        Cancel, DidChangeTextDocument, DidCloseTextDocument, DidOpenTextDocument, DidSaveTextDocument,
        Exit, Notification as _, PublishDiagnostics,
    },
    request::{
        CodeActionRequest, Completion, DocumentDiagnosticRequest, DocumentSymbolRequest,
        FoldingRangeRequest, GotoDefinition, HoverRequest, InlayHintRequest, PrepareRenameRequest,
        References, Rename, Request as _, SemanticTokensFullRequest, Shutdown,
    },
    CodeActionProviderCapability, CompletionOptions, CompletionResponse, DiagnosticOptions,
    DiagnosticServerCapabilities, DocumentDiagnosticReport, DocumentDiagnosticReportResult,
    FoldingRangeProviderCapability, FullDocumentDiagnosticReport, HoverProviderCapability,
    InitializeParams, OneOf, PositionEncodingKind, PublishDiagnosticsParams,
    RelatedFullDocumentDiagnosticReport, RenameOptions, SemanticTokensFullOptions,
    SemanticTokensLegend, SemanticTokensOptions, SemanticTokensServerCapabilities,
    ServerCapabilities, ServerInfo, TextDocumentSyncCapability, TextDocumentSyncKind, Uri,
};
use serde::Serialize;

use crate::analysis::{self, SEMANTIC_TOKEN_TYPES};
use crate::document::{DocumentStore, PositionEncoding};
use crate::knowledge::Locale;
use crate::server_ext;

pub fn run_stdio(locale: Locale) -> Result<(), Box<dyn Error>> {
    let (connection, io_threads) = Connection::stdio();
    let res = run_connection(&connection, locale);
    drop(connection);
    io_threads.join()?;
    res
}

pub fn run_connection(connection: &Connection, locale: Locale) -> Result<(), Box<dyn Error>> {
    let (init_id, init_params_val) = connection.initialize_start()?;
    let init_params: InitializeParams =
        serde_json::from_value(init_params_val).unwrap_or_default();

    let encoding = negotiate_encoding(&init_params);
    let encoding_kind = match encoding {
        PositionEncoding::Utf8 => PositionEncodingKind::UTF8,
        PositionEncoding::Utf16 => PositionEncodingKind::UTF16,
    };

    let mut capabilities = ServerCapabilities {
        position_encoding: Some(encoding_kind),
        text_document_sync: Some(TextDocumentSyncCapability::Kind(
            TextDocumentSyncKind::INCREMENTAL,
        )),
        hover_provider: Some(HoverProviderCapability::Simple(true)),
        completion_provider: Some(CompletionOptions {
            trigger_characters: Some(vec![" ".to_string(), ",".to_string()]),
            ..Default::default()
        }),
        definition_provider: Some(OneOf::Left(true)),
        references_provider: Some(OneOf::Left(true)),
        document_symbol_provider: Some(OneOf::Left(true)),
        rename_provider: Some(OneOf::Right(RenameOptions {
            prepare_provider: Some(true),
            work_done_progress_options: Default::default(),
        })),
        semantic_tokens_provider: Some(
            SemanticTokensServerCapabilities::SemanticTokensOptions(SemanticTokensOptions {
                legend: SemanticTokensLegend {
                    token_types: SEMANTIC_TOKEN_TYPES.to_vec(),
                    token_modifiers: Vec::new(),
                },
                full: Some(SemanticTokensFullOptions::Bool(true)),
                range: None,
                work_done_progress_options: Default::default(),
            }),
        ),
        inlay_hint_provider: Some(OneOf::Left(true)),
        folding_range_provider: Some(FoldingRangeProviderCapability::Simple(true)),
        code_action_provider: Some(CodeActionProviderCapability::Simple(true)),
        diagnostic_provider: Some(DiagnosticServerCapabilities::Options(DiagnosticOptions {
            identifier: Some("retroproc-lsp".to_string()),
            inter_file_dependencies: false,
            workspace_diagnostics: false,
            work_done_progress_options: Default::default(),
        })),
        ..Default::default()
    };
    server_ext::extend_capabilities(&mut capabilities);

    let init_result = serde_json::json!({
        "capabilities": capabilities,
        "serverInfo": ServerInfo {
            name: "retroproc-lsp".to_string(),
            version: Some(env!("CARGO_PKG_VERSION").to_string()),
        }
    });
    connection.initialize_finish(init_id, init_result)?;

    let mut store = DocumentStore::new();

    // Everything that has arrived is read before the next message is handled, so a cancelled
    // request is skipped and diagnostics run once for a burst of edits.
    let (tx, rx) = mpsc::channel();
    let receiver = connection.receiver.clone();
    std::thread::spawn(move || {
        for msg in receiver {
            if tx.send(msg).is_err() {
                break;
            }
        }
    });
    let mut queue: VecDeque<Message> = VecDeque::new();
    let mut changed: Vec<Uri> = Vec::new();

    loop {
        queue.extend(rx.try_iter());
        let msg = match queue.pop_front() {
            Some(msg) => msg,
            None => {
                if let Some(uri) = changed.pop() {
                    if let Some(doc) = store.get_mut(&uri) {
                        let version = doc.version;
                        let diags = analysis::diagnostics(doc, encoding);
                        publish_diagnostics(connection, uri, Some(version), diags)?;
                    }
                    continue;
                }
                match rx.recv() {
                    Ok(msg) => msg,
                    Err(_) => break,
                }
            }
        };
        match msg {
            Message::Request(req) if req.method == Shutdown::METHOD => {
                send_ok(connection, req.id, ())?;
            }
            Message::Request(req) if queue.iter().any(|m| cancels(m, &req.id)) => {
                send_err(connection, req.id, ErrorCode::RequestCanceled, "cancelled")?;
            }
            Message::Request(req) => handle_request(connection, &mut store, encoding, locale, req)?,
            Message::Notification(not) if not.method == Exit::METHOD => break,
            Message::Notification(not) => {
                if let Some(uri) = handle_notification(connection, &mut store, encoding, not)? {
                    if !changed.contains(&uri) {
                        changed.push(uri);
                    }
                }
            }
            Message::Response(_) => {}
        }
    }

    Ok(())
}

fn cancels(msg: &Message, id: &RequestId) -> bool {
    matches!(msg, Message::Notification(n) if n.method == Cancel::METHOD
        && serde_json::from_value::<RequestId>(n.params["id"].clone()).is_ok_and(|c| c == *id))
}

fn negotiate_encoding(params: &InitializeParams) -> PositionEncoding {
    if let Some(encodings) = params
        .capabilities
        .general
        .as_ref()
        .and_then(|g| g.position_encodings.as_ref())
    {
        if encodings.iter().any(|e| *e == PositionEncodingKind::UTF8) {
            return PositionEncoding::Utf8;
        }
    }
    PositionEncoding::Utf16
}

/// Returns the document whose diagnostics are out of date.
fn handle_notification(
    connection: &Connection,
    store: &mut DocumentStore,
    encoding: PositionEncoding,
    not: Notification,
) -> Result<Option<Uri>, Box<dyn Error>> {
    match not.method.as_str() {
        DidOpenTextDocument::METHOD => {
            if let Ok(params) =
                serde_json::from_value::<lsp_types::DidOpenTextDocumentParams>(not.params)
            {
                let uri = params.text_document.uri;
                let version = params.text_document.version;
                let doc = store.open(uri.clone(), version, params.text_document.text);
                let diags = analysis::diagnostics(doc, encoding);
                publish_diagnostics(connection, uri, Some(version), diags)?;
            }
        }
        DidChangeTextDocument::METHOD => {
            if let Ok(params) =
                serde_json::from_value::<lsp_types::DidChangeTextDocumentParams>(not.params)
            {
                let uri = params.text_document.uri;
                let version = params.text_document.version;
                if store.change(&uri, version, params.content_changes, encoding).is_some() {
                    return Ok(Some(uri));
                }
            }
        }
        DidSaveTextDocument::METHOD => {
            if let Ok(params) =
                serde_json::from_value::<lsp_types::DidSaveTextDocumentParams>(not.params)
            {
                let uri = params.text_document.uri;
                if let Some(doc) = store.get_mut(&uri) {
                    let version = doc.version;
                    let diags = analysis::diagnostics(doc, encoding);
                    publish_diagnostics(connection, uri, Some(version), diags)?;
                }
            }
        }
        DidCloseTextDocument::METHOD => {
            if let Ok(params) =
                serde_json::from_value::<lsp_types::DidCloseTextDocumentParams>(not.params)
            {
                let uri = params.text_document.uri;
                store.close(&uri);
                publish_diagnostics(connection, uri, None, Vec::new())?;
            }
        }
        _ => {}
    }
    Ok(None)
}

fn publish_diagnostics(
    connection: &Connection,
    uri: Uri,
    version: Option<i32>,
    diagnostics: Vec<lsp_types::Diagnostic>,
) -> Result<(), Box<dyn Error>> {
    let params = PublishDiagnosticsParams {
        uri,
        diagnostics,
        version,
    };
    let not = Notification::new(PublishDiagnostics::METHOD.to_string(), params);
    connection.sender.send(Message::Notification(not))?;
    Ok(())
}

fn handle_request(
    connection: &Connection,
    store: &mut DocumentStore,
    encoding: PositionEncoding,
    locale: Locale,
    req: Request,
) -> Result<(), Box<dyn Error>> {
    let id = req.id.clone();
    match req.method.as_str() {
        HoverRequest::METHOD => {
            let Ok(params) = serde_json::from_value::<lsp_types::HoverParams>(req.params) else {
                return send_err(connection, id, ErrorCode::InvalidParams, "invalid hover params");
            };
            let uri = params.text_document_position_params.text_document.uri;
            let pos = params.text_document_position_params.position;
            let result = store
                .get_mut(&uri)
                .and_then(|doc| analysis::hover(doc, pos, encoding, locale));
            send_ok(connection, id, result)
        }
        Completion::METHOD => {
            let Ok(params) = serde_json::from_value::<lsp_types::CompletionParams>(req.params)
            else {
                return send_err(
                    connection,
                    id,
                    ErrorCode::InvalidParams,
                    "invalid completion params",
                );
            };
            let uri = params.text_document_position.text_document.uri;
            let pos = params.text_document_position.position;
            let items = store
                .get_mut(&uri)
                .map(|doc| {
                    let mut items = analysis::completion(doc, pos, encoding, locale);
                    items.extend(server_ext::extra_completions(doc, pos, encoding, locale));
                    items
                })
                .unwrap_or_default();
            send_ok(connection, id, Some(CompletionResponse::Array(items)))
        }
        GotoDefinition::METHOD => {
            let Ok(params) = serde_json::from_value::<lsp_types::GotoDefinitionParams>(req.params)
            else {
                return send_err(
                    connection,
                    id,
                    ErrorCode::InvalidParams,
                    "invalid definition params",
                );
            };
            let uri = params.text_document_position_params.text_document.uri;
            let pos = params.text_document_position_params.position;
            let result = store
                .get_mut(&uri)
                .and_then(|doc| analysis::goto_definition(doc, pos, encoding));
            send_ok(connection, id, result)
        }
        References::METHOD => {
            let Ok(params) = serde_json::from_value::<lsp_types::ReferenceParams>(req.params)
            else {
                return send_err(
                    connection,
                    id,
                    ErrorCode::InvalidParams,
                    "invalid references params",
                );
            };
            let uri = params.text_document_position.text_document.uri;
            let pos = params.text_document_position.position;
            let include_decl = params.context.include_declaration;
            let locs = store
                .get_mut(&uri)
                .map(|doc| analysis::references(doc, pos, encoding, include_decl))
                .unwrap_or_default();
            send_ok(connection, id, Some(locs))
        }
        DocumentSymbolRequest::METHOD => {
            let Ok(params) = serde_json::from_value::<lsp_types::DocumentSymbolParams>(req.params)
            else {
                return send_err(
                    connection,
                    id,
                    ErrorCode::InvalidParams,
                    "invalid documentSymbol params",
                );
            };
            let uri = params.text_document.uri;
            let res = store
                .get_mut(&uri)
                .map(|doc| analysis::document_symbols(doc, encoding));
            send_ok(connection, id, res)
        }
        PrepareRenameRequest::METHOD => {
            let Ok(params) =
                serde_json::from_value::<lsp_types::TextDocumentPositionParams>(req.params)
            else {
                return send_err(
                    connection,
                    id,
                    ErrorCode::InvalidParams,
                    "invalid prepareRename params",
                );
            };
            let res = store
                .get(&params.text_document.uri)
                .and_then(|doc| analysis::prepare_rename(doc, params.position, encoding));
            send_ok(connection, id, res)
        }
        Rename::METHOD => {
            let Ok(params) = serde_json::from_value::<lsp_types::RenameParams>(req.params) else {
                return send_err(connection, id, ErrorCode::InvalidParams, "invalid rename params");
            };
            let uri = params.text_document_position.text_document.uri;
            let pos = params.text_document_position.position;
            let res = store
                .get(&uri)
                .and_then(|doc| analysis::rename(doc, pos, params.new_name, encoding));
            send_ok(connection, id, res)
        }
        SemanticTokensFullRequest::METHOD => {
            let Ok(params) = serde_json::from_value::<lsp_types::SemanticTokensParams>(req.params)
            else {
                return send_err(
                    connection,
                    id,
                    ErrorCode::InvalidParams,
                    "invalid semanticTokens params",
                );
            };
            let res = store
                .get(&params.text_document.uri)
                .map(|doc| analysis::semantic_tokens(doc, encoding));
            send_ok(connection, id, res)
        }
        InlayHintRequest::METHOD => {
            let Ok(params) = serde_json::from_value::<lsp_types::InlayHintParams>(req.params)
            else {
                return send_err(
                    connection,
                    id,
                    ErrorCode::InvalidParams,
                    "invalid inlayHint params",
                );
            };
            let hints = store
                .get(&params.text_document.uri)
                .map(|doc| analysis::inlay_hints(doc, params.range, encoding, locale))
                .unwrap_or_default();
            send_ok(connection, id, Some(hints))
        }
        FoldingRangeRequest::METHOD => {
            let Ok(params) = serde_json::from_value::<lsp_types::FoldingRangeParams>(req.params)
            else {
                return send_err(
                    connection,
                    id,
                    ErrorCode::InvalidParams,
                    "invalid foldingRange params",
                );
            };
            let ranges = store
                .get(&params.text_document.uri)
                .map(analysis::folding_ranges)
                .unwrap_or_default();
            send_ok(connection, id, Some(ranges))
        }
        CodeActionRequest::METHOD => {
            let Ok(params) = serde_json::from_value::<lsp_types::CodeActionParams>(req.params)
            else {
                return send_err(
                    connection,
                    id,
                    ErrorCode::InvalidParams,
                    "invalid codeAction params",
                );
            };
            let actions = store
                .get(&params.text_document.uri)
                .map(|doc| analysis::code_actions(doc, params.range, encoding))
                .unwrap_or_default();
            send_ok(connection, id, Some(actions))
        }
        DocumentDiagnosticRequest::METHOD => {
            let Ok(params) =
                serde_json::from_value::<lsp_types::DocumentDiagnosticParams>(req.params)
            else {
                return send_err(
                    connection,
                    id,
                    ErrorCode::InvalidParams,
                    "invalid diagnostic params",
                );
            };
            let items = store
                .get_mut(&params.text_document.uri)
                .map(|doc| analysis::diagnostics(doc, encoding))
                .unwrap_or_default();
            let report = DocumentDiagnosticReportResult::Report(DocumentDiagnosticReport::Full(
                RelatedFullDocumentDiagnosticReport {
                    related_documents: None,
                    full_document_diagnostic_report: FullDocumentDiagnosticReport {
                        result_id: None,
                        items,
                    },
                },
            ));
            send_ok(connection, id, report)
        }
        method => match server_ext::handle(store, encoding, locale, method, &req.params) {
            Some(Ok(v)) => send_ok(connection, id, v),
            Some(Err(e)) => send_err(connection, id, ErrorCode::InvalidParams, &e),
            None => send_err(connection, id, ErrorCode::MethodNotFound, "method not found"),
        },
    }
}

fn send_ok<T: Serialize>(
    connection: &Connection,
    id: RequestId,
    result: T,
) -> Result<(), Box<dyn Error>> {
    let val = serde_json::to_value(result)?;
    let resp = Response::new_ok(id, val);
    connection.sender.send(Message::Response(resp))?;
    Ok(())
}

fn send_err(
    connection: &Connection,
    id: RequestId,
    code: ErrorCode,
    msg: &str,
) -> Result<(), Box<dyn Error>> {
    let resp = Response::new_err(id, code as i32, msg.to_string());
    connection.sender.send(Message::Response(resp))?;
    Ok(())
}

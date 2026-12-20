use std::path::Path;
use std::str::FromStr;

use retroproc_lsp::analysis;
use retroproc_lsp::document::{
    path_to_uri, position_to_offset, uri_to_path, Document, PositionEncoding,
};
use retroproc_lsp::knowledge::Locale;
use retroproc_lsp::server;
use lsp_server::{Connection, Message, Notification, Request, RequestId};
use lsp_types::{
    notification::{DidOpenTextDocument, Initialized, Notification as _},
    request::{
        Completion, GotoDefinition, HoverRequest, Initialize, Request as _, Shutdown,
    },
    CompletionParams, CompletionResponse, DidOpenTextDocumentParams, GeneralClientCapabilities,
    GotoDefinitionParams, GotoDefinitionResponse, HoverContents, HoverParams, InitializeParams,
    InitializedParams, MarkupContent, Position, PositionEncodingKind, Range,
    TextDocumentContentChangeEvent, TextDocumentIdentifier, TextDocumentItem,
    TextDocumentPositionParams, Uri,
};

fn test_uri(name: &str) -> Uri {
    Uri::from_str(&format!("file:///tmp/{name}")).expect("valid uri")
}

#[test]
fn test_incremental_sync_crlf_lf_utf8_utf16() {
    let uri = test_uri("sync.asm");
    // Contains multi-byte / non-BMP emoji in comment to test UTF-8 vs UTF-16
    let initial = "ORG 100h\r\n; 😀\r\nMOV AX, 1\r\n";
    let mut doc = Document::new(uri.clone(), 1, initial.to_string());

    // UTF-16: emoji 😀 is 2 code units; after "; 😀" (4 UTF-16 units) replace end of line
    let pos_utf16 = Position::new(1, 4);
    let off_utf16 = position_to_offset(&doc.text, pos_utf16, PositionEncoding::Utf16);
    // UTF-8: emoji 😀 is 4 bytes; "; 😀" is 6 bytes
    let pos_utf8 = Position::new(1, 6);
    let off_utf8 = position_to_offset(&doc.text, pos_utf8, PositionEncoding::Utf8);
    assert_eq!(off_utf16, off_utf8);

    // Incremental change on line 2 (CRLF): replace "1" with "42h"
    doc.apply_changes(
        2,
        vec![TextDocumentContentChangeEvent {
            range: Some(Range::new(Position::new(2, 8), Position::new(2, 9))),
            range_length: None,
            text: "42h".to_string(),
        }],
        PositionEncoding::Utf16,
    );
    assert_eq!(doc.version, 2);
    assert!(doc.text.contains("MOV AX, 42h\r\n"));

    // LF incremental edit
    let mut doc_lf = Document::new(uri, 1, "ORG 100h\nMOV BX, 5\n".to_string());
    doc_lf.apply_changes(
        2,
        vec![TextDocumentContentChangeEvent {
            range: Some(Range::new(Position::new(1, 4), Position::new(1, 6))),
            range_length: None,
            text: "CX".to_string(),
        }],
        PositionEncoding::Utf8,
    );
    assert_eq!(doc_lf.text, "ORG 100h\nMOV CX, 5\n");
}

#[test]
fn test_cross_platform_uri_path_roundtrip() {
    let win_uri = Uri::from_str("file:///C:/Users/Emir/test%20file.asm").unwrap();
    let win_path = uri_to_path(&win_uri).unwrap();
    assert_eq!(win_path.to_str().unwrap(), "C:/Users/Emir/test file.asm");

    let back = path_to_uri(Path::new("C:\\Users\\Emir\\test file.asm")).unwrap();
    assert_eq!(back.as_str(), "file:///C:/Users/Emir/test%20file.asm");

    let unix_uri = Uri::from_str("file:///home/emir/main.asm").unwrap();
    let unix_path = uri_to_path(&unix_uri).unwrap();
    assert_eq!(unix_path.to_str().unwrap(), "/home/emir/main.asm");
    let unix_back = path_to_uri(Path::new("/home/emir/main.asm")).unwrap();
    assert_eq!(unix_back.as_str(), "file:///home/emir/main.asm");
}

#[test]
fn test_diagnostics_parity_with_assemble() {
    let uri = test_uri("diag.asm");
    let mut doc_ok = Document::new(uri.clone(), 1, "ORG 100h\nMOV AX, 1\nHLT\n".to_string());
    assert!(analysis::diagnostics(&mut doc_ok, PositionEncoding::Utf16).is_empty());

    let mut doc_err = Document::new(uri, 1, "ORG 100h\nINVALID_OP AX, 1\n".to_string());
    let diags = analysis::diagnostics(&mut doc_err, PositionEncoding::Utf16);
    assert!(!diags.is_empty());
    assert_eq!(diags[0].range.start.line, 1);
}

#[test]
fn test_semantic_tokens_delta_encoding() {
    let uri = test_uri("tok.asm");
    let doc = Document::new(
        uri,
        1,
        "ORG 100h\nstart: MOV AX, 'hi' ; comment\nPRINTN 'ok'\n".to_string(),
    );
    let res = analysis::semantic_tokens(&doc, PositionEncoding::Utf8);
    let lsp_types::SemanticTokensResult::Tokens(tokens) = res else {
        panic!("expected full tokens");
    };
    assert!(!tokens.data.is_empty());
    // First token is ORG at line 0, col 0
    assert_eq!(tokens.data[0].delta_line, 0);
    assert_eq!(tokens.data[0].delta_start, 0);
    assert_eq!(tokens.data[0].length, 3);
}

#[test]
fn test_context_aware_completion() {
    let uri = test_uri("comp.asm");
    let mut doc = Document::new(
        uri,
        1,
        "ORG 100h\nINT \nMOV AH, \nOUT \nmy_var DB 5\n".to_string(),
    );

    let int_items = analysis::completion(&mut doc, Position::new(1, 4), PositionEncoding::Utf16, Locale::En);
    assert!(int_items.iter().any(|i| i.label == "21h"));

    let ah_items = analysis::completion(&mut doc, Position::new(2, 8), PositionEncoding::Utf16, Locale::En);
    assert!(ah_items.iter().any(|i| i.label == "09h"));
    assert!(ah_items.iter().any(|i| i.label == "4Ch"));

    let port_items = analysis::completion(&mut doc, Position::new(3, 4), PositionEncoding::Utf16, Locale::En);
    assert!(port_items.iter().any(|i| i.label == "199"));
}

#[test]
fn test_hover_instruction_and_user_symbol_bilingual() {
    let uri = test_uri("hover.asm");
    let mut doc = Document::new(
        uri,
        1,
        "ORG 100h\nmy_val EQU 42\nMOV AX, my_val\nINT 21h\n".to_string(),
    );

    let h_mov = analysis::hover(&mut doc, Position::new(2, 1), PositionEncoding::Utf16, Locale::Tr)
        .expect("hover on MOV");
    let HoverContents::Markup(MarkupContent { value, .. }) = h_mov.contents else {
        panic!("expected markdown");
    };
    assert!(value.contains("MOV"));

    let h_sym = analysis::hover(&mut doc, Position::new(2, 9), PositionEncoding::Utf16, Locale::En)
        .expect("hover on my_val");
    let HoverContents::Markup(MarkupContent { value: sym_val, .. }) = h_sym.contents else {
        panic!("expected markdown");
    };
    assert!(sym_val.to_ascii_lowercase().contains("my_val"));
    assert!(sym_val.contains("42"));

    let h_int = analysis::hover(&mut doc, Position::new(3, 4), PositionEncoding::Utf16, Locale::En)
        .expect("hover on 21h");
    let HoverContents::Markup(MarkupContent { value: int_val, .. }) = h_int.contents else {
        panic!("expected markdown");
    };
    assert!(int_val.contains("INT 21h"));
}

#[test]
fn test_definition_references_rename_symbols_hints_folding_actions() {
    let uri = test_uri("all.asm");
    let src = "my_proc PROC\n    MOV AH, 4Ch\n    INT 21h\n    OUT 199, AL\n    RET\nmy_proc ENDP\nCALL my_proc\nPRINT_NUM\n";
    let mut doc = Document::new(uri.clone(), 1, src.to_string());

    // Definition
    let def = analysis::goto_definition(&mut doc, Position::new(6, 6), PositionEncoding::Utf16)
        .expect("goto definition");
    let GotoDefinitionResponse::Scalar(loc) = def else {
        panic!("expected scalar location");
    };
    assert_eq!(loc.range.start.line, 0);

    // References
    let refs = analysis::references(&mut doc, Position::new(0, 1), PositionEncoding::Utf16, true);
    assert_eq!(refs.len(), 3); // line 0, line 5, line 6

    // Document symbols
    let syms = analysis::document_symbols(&mut doc, PositionEncoding::Utf16);
    let lsp_types::DocumentSymbolResponse::Flat(list) = syms else {
        panic!("expected flat symbols");
    };
    assert!(list.iter().any(|s| s.name.eq_ignore_ascii_case("my_proc")));

    // Prepare rename & rename
    assert!(analysis::prepare_rename(&doc, Position::new(0, 1), PositionEncoding::Utf16).is_some());
    assert!(analysis::prepare_rename(&doc, Position::new(1, 5), PositionEncoding::Utf16).is_none()); // MOV is reserved
    let edit = analysis::rename(&doc, Position::new(6, 6), "renamed_proc".to_string(), PositionEncoding::Utf16)
        .expect("rename");
    let edits = edit.changes.unwrap();
    assert_eq!(edits[&uri].len(), 3);

    // Inlay hints
    let hints = analysis::inlay_hints(
        &doc,
        Range::new(Position::new(0, 0), Position::new(7, 0)),
        PositionEncoding::Utf16,
        Locale::En,
    );
    assert!(hints.len() >= 3); // MOV AH, 4Ch; INT 21h; OUT 199, AL

    // Folding ranges
    let folds = analysis::folding_ranges(&doc);
    assert_eq!(folds.len(), 1);
    assert_eq!(folds[0].start_line, 0);
    assert_eq!(folds[0].end_line, 5);

    // Code actions (missing ORG 100h + missing DEFINE_PRINT_NUM)
    let actions = analysis::code_actions(
        &doc,
        Range::new(Position::new(0, 0), Position::new(7, 0)),
        PositionEncoding::Utf16,
    );
    assert!(actions.len() >= 2);
}

#[test]
fn test_goto_definition_follows_include_file() {
    let dir = std::env::temp_dir().join("emu8086_lsp_inc_test");
    std::fs::create_dir_all(&dir).unwrap();
    let inc_path = dir.join("helpers.inc");
    std::fs::write(&inc_path, "helper_fn PROC\n  RET\nhelper_fn ENDP\n").unwrap();

    let main_path = dir.join("main.asm");
    let main_uri = path_to_uri(&main_path).unwrap();
    let mut doc = Document::new(
        main_uri,
        1,
        "ORG 100h\nINCLUDE 'helpers.inc'\nCALL helper_fn\n".to_string(),
    );

    let def = analysis::goto_definition(&mut doc, Position::new(2, 6), PositionEncoding::Utf16)
        .expect("should resolve helper_fn in helpers.inc");
    let GotoDefinitionResponse::Scalar(loc) = def else {
        panic!("expected scalar");
    };
    assert!(loc.uri.as_str().ends_with("helpers.inc"));
    assert_eq!(loc.range.start.line, 0);

    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_lsp_protocol_roundtrip_via_memory_connection() {
    let (server_conn, client_conn) = Connection::memory();

    let server_thread = std::thread::spawn(move || {
        server::run_connection(&server_conn, Locale::En).expect("server run");
    });

    // 1. initialize
    let init_params = InitializeParams {
        capabilities: lsp_types::ClientCapabilities {
            general: Some(GeneralClientCapabilities {
                position_encodings: Some(vec![PositionEncodingKind::UTF8]),
                ..Default::default()
            }),
            ..Default::default()
        },
        ..Default::default()
    };
    client_conn
        .sender
        .send(Message::Request(Request::new(
            RequestId::from(1),
            Initialize::METHOD.to_string(),
            init_params,
        )))
        .unwrap();

    let init_resp = match client_conn.receiver.recv().unwrap() {
        Message::Response(r) => r,
        other => panic!("expected init response, got {other:?}"),
    };
    assert!(init_resp.error.is_none());
    let init_val = init_resp.result.unwrap();
    assert_eq!(init_val["capabilities"]["positionEncoding"], "utf-8");

    // 2. initialized
    client_conn
        .sender
        .send(Message::Notification(Notification::new(
            Initialized::METHOD.to_string(),
            InitializedParams {},
        )))
        .unwrap();

    // 3. didOpen
    let uri = test_uri("proto.asm");
    client_conn
        .sender
        .send(Message::Notification(Notification::new(
            DidOpenTextDocument::METHOD.to_string(),
            DidOpenTextDocumentParams {
                text_document: TextDocumentItem {
                    uri: uri.clone(),
                    language_id: "asm8086".to_string(),
                    version: 1,
                    text: "ORG 100h\nstart:\nMOV AX, 1\nJMP start\nINT ".to_string(),
                },
            },
        )))
        .unwrap();

    // Expect publishDiagnostics notification
    let diag_msg = client_conn.receiver.recv().unwrap();
    assert!(matches!(diag_msg, Message::Notification(_)));

    // 4. hover on MOV
    client_conn
        .sender
        .send(Message::Request(Request::new(
            RequestId::from(2),
            HoverRequest::METHOD.to_string(),
            HoverParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(2, 1),
                },
                work_done_progress_params: Default::default(),
            },
        )))
        .unwrap();
    let hover_resp = match client_conn.receiver.recv().unwrap() {
        Message::Response(r) => r,
        other => panic!("expected hover response, got {other:?}"),
    };
    assert!(hover_resp.result.unwrap().to_string().contains("MOV"));

    // 5. completion after INT
    client_conn
        .sender
        .send(Message::Request(Request::new(
            RequestId::from(3),
            Completion::METHOD.to_string(),
            CompletionParams {
                text_document_position: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri: uri.clone() },
                    position: Position::new(4, 4),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
                context: None,
            },
        )))
        .unwrap();
    let comp_resp = match client_conn.receiver.recv().unwrap() {
        Message::Response(r) => r,
        other => panic!("expected completion response, got {other:?}"),
    };
    let comp_parsed: CompletionResponse = serde_json::from_value(comp_resp.result.unwrap()).unwrap();
    let CompletionResponse::Array(items) = comp_parsed else {
        panic!("expected array");
    };
    assert!(items.iter().any(|i| i.label == "21h"));

    // 6. definition on JMP start
    client_conn
        .sender
        .send(Message::Request(Request::new(
            RequestId::from(4),
            GotoDefinition::METHOD.to_string(),
            GotoDefinitionParams {
                text_document_position_params: TextDocumentPositionParams {
                    text_document: TextDocumentIdentifier { uri },
                    position: Position::new(3, 5),
                },
                work_done_progress_params: Default::default(),
                partial_result_params: Default::default(),
            },
        )))
        .unwrap();
    let def_resp = match client_conn.receiver.recv().unwrap() {
        Message::Response(r) => r,
        other => panic!("expected def response, got {other:?}"),
    };
    let def_parsed: GotoDefinitionResponse = serde_json::from_value(def_resp.result.unwrap()).unwrap();
    let GotoDefinitionResponse::Scalar(loc) = def_parsed else {
        panic!("expected scalar");
    };
    assert_eq!(loc.range.start.line, 1);

    // 7. shutdown + exit
    client_conn
        .sender
        .send(Message::Request(Request::new(
            RequestId::from(5),
            Shutdown::METHOD.to_string(),
            (),
        )))
        .unwrap();
    let shut_resp = match client_conn.receiver.recv().unwrap() {
        Message::Response(r) => r,
        other => panic!("expected shutdown response, got {other:?}"),
    };
    assert!(shut_resp.error.is_none());

    client_conn
        .sender
        .send(Message::Notification(Notification::new(
            "exit".to_string(),
            (),
        )))
        .unwrap();

    server_thread.join().unwrap();
}

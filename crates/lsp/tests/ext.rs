//! Linting, formatting, signature help, snippets and workspace symbols over the protocol functions.

use retroproc_lsp::analysis;
use retroproc_lsp::document::{path_to_uri, DocumentStore, PositionEncoding::Utf16};
use retroproc_lsp::knowledge::Locale;
use retroproc_lsp::server_ext::{extend_capabilities, handle};
use lsp_types::{Diagnostic, NumberOrString, Position, ServerCapabilities, Uri};
use serde_json::{json, Value};

fn open(text: &str) -> (DocumentStore, Uri) {
    let uri: Uri = "file:///nowhere/a.asm".parse().unwrap();
    let mut store = DocumentStore::new();
    store.open(uri.clone(), 1, text.into());
    (store, uri)
}

fn ask(store: &mut DocumentStore, method: &str, params: Value) -> Value {
    handle(store, Utf16, Locale::En, method, &params).expect("known method").expect("no error")
}

#[test]
fn announces_what_it_handles() {
    let mut caps = ServerCapabilities::default();
    extend_capabilities(&mut caps);
    let v = serde_json::to_value(caps).unwrap();
    for key in [
        "documentFormattingProvider",
        "documentRangeFormattingProvider",
        "signatureHelpProvider",
        "workspaceSymbolProvider",
    ] {
        assert!(!v[key].is_null(), "{key}");
    }
    assert!(handle(&mut DocumentStore::new(), Utf16, Locale::En, "x/unknown", &Value::Null).is_none());
    assert!(handle(&mut DocumentStore::new(), Utf16, Locale::En, "workspace/symbol", &Value::Null).unwrap().is_err());
}

#[test]
fn formatting_sends_only_changed_lines() {
    let (mut store, uri) = open("org 100h\r\nmov ax,1 ; ğ\r\n    ret\r\nnop\r\n");
    let options = json!({"tabSize": 4, "insertSpaces": true});
    let all = ask(&mut store, "textDocument/formatting", json!({"textDocument": {"uri": uri}, "options": options}));
    assert_eq!(
        all,
        json!([
            {"range": {"start": {"line": 1, "character": 0}, "end": {"line": 1, "character": 12}}, "newText": "    mov     ax, 1  ; ğ"},
            {"range": {"start": {"line": 3, "character": 0}, "end": {"line": 3, "character": 3}}, "newText": "    nop"},
        ])
    );
    let range = json!({"start": {"line": 2, "character": 0}, "end": {"line": 4, "character": 0}});
    let part = ask(
        &mut store,
        "textDocument/rangeFormatting",
        json!({"textDocument": {"uri": uri}, "range": range, "options": options}),
    );
    assert_eq!(part.as_array().unwrap().len(), 1);
    // A document that is not open gives null, not an error.
    let gone = json!({"textDocument": {"uri": "file:///gone.asm"}, "options": options});
    assert!(ask(&mut store, "textDocument/formatting", gone).is_null());
}

#[test]
fn formatting_adds_and_removes_lines() {
    let text = "\n\norg 100h\nstart:MOV ax,1\n\n\n\nret\nf proc\nret\nf endp\n\n\n";
    let (mut store, uri) = open(text);
    let options = json!({"tabSize": 4, "insertSpaces": true});
    let all = ask(&mut store, "textDocument/formatting", json!({"textDocument": {"uri": uri}, "options": options}));
    // All ASCII, so columns are bytes.
    let at = |p: &Value| {
        let line = p["line"].as_u64().unwrap() as usize;
        let start: usize = text.split('\n').take(line).map(|l| l.len() + 1).sum();
        start + p["character"].as_u64().unwrap() as usize
    };
    let mut done = text.to_string();
    let mut limit = text.len();
    for e in all.as_array().unwrap().iter().rev() {
        let (a, b) = (at(&e["range"]["start"]), at(&e["range"]["end"]));
        assert!(a <= b && b <= limit, "edits overlap");
        done.replace_range(a..b, e["newText"].as_str().unwrap());
        limit = a;
    }
    assert_eq!(done, "org 100h\nstart:\n    mov     ax, 1\n\n    ret\n\nf proc\n    ret\nf endp\n");
}

#[test]
fn signature_help_marks_the_operand() {
    let (mut store, uri) = open("org 100h\nmov ds, ");
    let at = |c| json!({"textDocument": {"uri": uri}, "position": {"line": 1, "character": c}});
    let v = ask(&mut store, "textDocument/signatureHelp", at(8));
    let active = v["activeSignature"].as_u64().unwrap() as usize;
    assert_eq!(v["signatures"][active]["label"], "MOV sreg, reg16");
    assert_eq!(v["activeParameter"], 1);
    assert!(ask(&mut store, "textDocument/signatureHelp", at(2)).is_null());
}

#[test]
fn linter_warnings_are_diagnostics() {
    let (mut store, uri) = open("org 100h\n  mov dl, 'ğ' ; ğ\n  int 21h ; x\nret");
    let doc = store.get_mut(&uri).unwrap();
    let found: Vec<Diagnostic> = analysis::diagnostics(doc, Utf16);
    let d = found.iter().find(|d| d.code == Some(NumberOrString::String("int21-no-ah".into()))).expect("warning");
    assert_eq!((d.range.start, d.range.end), (Position::new(2, 2), Position::new(2, 9)));
}

#[test]
fn snippets_complete_at_the_start_of_a_line() {
    let (mut store, uri) = open("pri\nmov lo");
    let doc = store.get_mut(&uri).unwrap();
    let items = analysis::completion(doc, Position::new(0, 3), Utf16, Locale::En);
    let extra = retroproc_lsp::server_ext::extra_completions(doc, Position::new(0, 3), Utf16, Locale::En);
    let names: Vec<_> = extra.iter().map(|i| i.label.as_str()).collect();
    assert_eq!(names, ["printer", "print9", "printnum"]);
    assert!(extra.iter().all(|i| !i.insert_text.as_ref().unwrap().contains("${")));
    assert!(!items.is_empty());
    let none = retroproc_lsp::server_ext::extra_completions(doc, Position::new(1, 6), Utf16, Locale::En);
    assert!(none.is_empty());
}

#[test]
fn workspace_symbols_cover_open_and_neighbour_files() {
    let dir = std::env::temp_dir().join(format!("retroproc-lsp-ws-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("b.asm"), "org 100h\nhelper:\nret").unwrap();
    std::fs::write(dir.join("notes.txt"), "helper2:").unwrap();
    let uri = path_to_uri(&dir.join("a.asm")).unwrap();
    let mut store = DocumentStore::new();
    store.open(uri.clone(), 1, "org 100h\nhelp_me: ret\nother: ret".into());
    analysis::diagnostics(store.get_mut(&uri).unwrap(), Utf16);
    let found = ask(&mut store, "workspace/symbol", json!({"query": "help"}));
    let mut names: Vec<_> = found.as_array().unwrap().iter().map(|s| s["name"].as_str().unwrap().to_uppercase()).collect();
    names.sort();
    std::fs::remove_dir_all(&dir).unwrap();
    assert_eq!(names, ["HELPER", "HELP_ME"]);
}

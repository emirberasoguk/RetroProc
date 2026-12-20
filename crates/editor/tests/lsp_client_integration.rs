use std::path::PathBuf;
use std::time::{Duration, Instant};

use retroproc_editor::LspClient;

fn server() -> Option<PathBuf> {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let bin = manifest_dir
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("target/debug/retroproc-lsp");
    if !bin.is_file() {
        eprintln!("Skipping: {:?} not built", bin);
        return None;
    }
    Some(bin)
}

/// The answer, or a panic after 10 seconds.
fn wait(call: &retroproc_editor::lsp_client::LspCall) -> Result<serde_json::Value, String> {
    let end = Instant::now() + Duration::from_secs(10);
    while Instant::now() < end {
        if let Some(r) = call.poll() {
            return r;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    panic!("no answer");
}

#[test]
fn edits_with_wide_characters_keep_the_server_in_sync() {
    let Some(bin) = server() else { return };
    let mut client = LspClient::spawn(&bin).expect("spawn");
    let uri = "file:///tmp/sync.asm";
    let mut v = client.sync(uri, "org 100h\r\n; \u{1F600} şey\r\nret\r\n").unwrap();
    assert_eq!(client.sync(uri, "org 100h\r\n; \u{1F600} şey\r\nret\r\n").unwrap(), v, "no change, no message");
    for text in [
        "org 100h\r\n; \u{1F600}\u{1F601} şeyğ\r\nret\r\n",
        "org 100h\r\n; \u{1F601} İşĞ\r\nsay\u{131} dw 1\r\nson: ret\r\n",
        "org 100h\n; \u{1F601} İşĞ\nson: ret\n",
        "org 100h\n; ı \u{1F601}\nyok1\nson: ret\n",
    ] {
        let next = client.sync(uri, text).unwrap();
        assert_eq!(next, v + 1);
        v = next;
    }
    // A wrong offset anywhere above would change these answers.
    let syms = client.document_symbols(uri).unwrap();
    assert_eq!(syms.iter().map(|s| (s.name.as_str(), s.line)).collect::<Vec<_>>(), [("son", 4)]);
    let end = Instant::now() + Duration::from_secs(10);
    let diags = loop {
        if let Some(d) = client.diagnostics(uri) {
            break d;
        }
        assert!(Instant::now() < end, "no diagnostics");
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(diags.iter().map(|d| d.line).collect::<Vec<_>>(), [3]);
    client.shutdown();
}

#[test]
fn a_killed_server_ends_requests_at_once() {
    let Some(bin) = server() else { return };
    let mut client = LspClient::spawn(&bin).expect("spawn");
    let uri = "file:///tmp/kill.asm";
    client.did_open(uri, "org 100h\nret\n").unwrap();
    let hover = || serde_json::json!({ "textDocument": { "uri": uri }, "position": { "line": 1, "character": 1 } });
    let call = client.start("textDocument/hover", hover()).unwrap();
    assert!(wait(&call).is_ok());
    let dropped = client.start("textDocument/hover", hover()).unwrap();
    client.cancel(dropped);
    client.kill_process();
    let end = Instant::now() + Duration::from_secs(10);
    while client.is_alive() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(2));
    }
    assert!(!client.is_alive());
    let start = Instant::now();
    assert!(client.request("textDocument/hover", hover()).is_err());
    assert!(client.start("textDocument/hover", hover()).is_err());
    let _ = client.sync(uri, "org 100h\n");
    assert!(start.elapsed() < Duration::from_millis(500), "a dead server must not block");
}

#[test]
fn lsp_client_stdio_roundtrip_with_retroproc_lsp() {
    let Some(bin) = server() else { return };

    let mut client = LspClient::spawn(&bin).expect("spawn retroproc-lsp");
    let uri = "file:///tmp/test_8086.asm";
    let src = "org 100h\nmov ax, val1\nhlt\nval1 dw 42\n";
    client.did_open(uri, src).expect("did_open");

    let hover = client.hover(uri, 1, 1).expect("hover");
    assert!(hover.is_some(), "expected hover doc for mov");

    let comp = client.completion(uri, 1, 2).expect("completion");
    assert!(!comp.is_empty(), "expected completion items");

    let def = client.goto_definition(uri, 1, 9).expect("goto_definition");
    assert!(def.is_some(), "expected definition for val1");
    assert_eq!(def.unwrap().line, 3);

    let syms = client.document_symbols(uri).expect("document_symbols");
    assert!(syms.iter().any(|s| s.name.eq_ignore_ascii_case("val1")));

    let edits = client.rename(uri, 1, 9, "counter").expect("rename");
    assert_eq!(edits.len(), 2);

    client.shutdown();
}

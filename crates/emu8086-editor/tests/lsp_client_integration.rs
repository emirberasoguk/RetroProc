use std::path::PathBuf;

use emu8086_editor::LspClient;

#[test]
fn lsp_client_stdio_roundtrip_with_emu8086_lsp() {
    let manifest_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let bin = manifest_dir
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .join("target/debug/emu8086-lsp");
    if !bin.is_file() {
        eprintln!("Skipping lsp_client_stdio_roundtrip: {:?} not built", bin);
        return;
    }

    let mut client = LspClient::spawn(&bin).expect("spawn emu8086-lsp");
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

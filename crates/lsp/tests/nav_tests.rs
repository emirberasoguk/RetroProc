use std::str::FromStr;

use retroproc_lsp::analysis;
use retroproc_lsp::document::{position_to_offset, Document, PositionEncoding};
use retroproc_lsp::knowledge::Locale;
use retroproc_lsp::server;
use lsp_server::{Connection, Message, Notification, Request, RequestId};
use lsp_types::{CodeActionOrCommand, HoverContents, Position, Range, SemanticTokensResult, Uri};
use serde_json::{json, Value};

const ENC: PositionEncoding = PositionEncoding::Utf16;

fn doc(text: &str) -> Document {
    Document::new(Uri::from_str("file:///tmp/nav.asm").unwrap(), 1, text.into())
}

fn labels(text: &str, line: u32, col: u32) -> Vec<String> {
    analysis::completion(&mut doc(text), Position::new(line, col), ENC, Locale::En).into_iter().map(|i| i.label).collect()
}

/// Every offered fix as (title, text after applying it).
fn fixes(text: &str, line: u32) -> Vec<(String, String)> {
    let at = Range::new(Position::new(line, 0), Position::new(line, 0));
    analysis::code_actions(&doc(text), at, ENC)
        .into_iter()
        .map(|a| {
            let CodeActionOrCommand::CodeAction(a) = a else { panic!("command") };
            let mut out = text.to_string();
            for e in a.edit.unwrap().changes.unwrap().into_values().flatten() {
                let r = position_to_offset(text, e.range.start, ENC)..position_to_offset(text, e.range.end, ENC);
                out.replace_range(r, &e.new_text);
            }
            (a.title, out)
        })
        .collect()
}

#[test]
fn completion_depends_on_the_position_in_the_statement() {
    let src = "org 100h\nm\nmov ax, \nsay\u{131}: nop\nCounter dw 1 ; \nx: in\n";
    let start = labels(src, 1, 1);
    assert!(start.contains(&"MOV".into()) && !start.contains(&"AX".into()));
    let operand = labels(src, 2, 8);
    assert!(operand.contains(&"AX".into()) && operand.contains(&"OFFSET".into()));
    assert!(operand.contains(&"Counter".into()), "symbols keep their spelling");
    assert!(!operand.contains(&"MOV".into()) && !operand.contains(&"ORG".into()));
    assert!(labels(src, 4, 15).is_empty(), "nothing inside a comment");
    assert!(labels(src, 5, 5).contains(&"INC".into()), "`in` is still the first word");
}

#[test]
fn semantic_tokens_tell_symbols_apart() {
    let src = "org 100h\ncall topla\nson: mov ax, veri\nveri dw MAX\nMAX equ 5\ntopla proc\nret\ntopla endp\nbilinmeyen\n";
    let SemanticTokensResult::Tokens(t) = analysis::semantic_tokens(&doc(src), ENC) else { panic!() };
    let lines: Vec<Vec<char>> = src.lines().map(|l| l.chars().collect()).collect();
    let (mut line, mut col) = (0usize, 0usize);
    let mut got = Vec::new();
    for t in &t.data {
        if t.delta_line > 0 {
            col = 0;
        }
        line += t.delta_line as usize;
        col += t.delta_start as usize;
        let word: String = lines[line][col..col + t.length as usize].iter().collect();
        got.push((word, analysis::SEMANTIC_TOKEN_TYPES[t.token_type as usize].as_str().to_string()));
    }
    for (word, kind) in [("topla", "function"), ("son", "label"), ("veri", "property"), ("MAX", "enumMember"), ("ax", "variable")] {
        assert!(got.contains(&(word.into(), kind.into())), "{word} {kind} {got:?}");
    }
    assert!(!got.iter().any(|g| g.0 == "bilinmeyen"));
}

#[test]
fn hover_shows_affected_flags() {
    for (text, locale, want) in [
        ("adc ax, bx", Locale::En, "**Flags:** `CF OF SF ZF AF PF`"),
        ("jnz son", Locale::Tr, "**Bayraklar:** değişmez"),
    ] {
        let h = analysis::hover(&mut doc(text), Position::new(0, 1), ENC, locale).unwrap();
        let HoverContents::Markup(m) = h.contents else { panic!() };
        assert!(m.value.contains(want), "{}", m.value);
        assert!(!m.value.contains("8086/8087"), "{}", m.value);
    }
}

#[test]
fn fix_for_missing_org_goes_below_the_directives() {
    let f = fixes("#make_com#\nname \"a\"\nmov ax, 1\nret\n", 2);
    assert_eq!(f, [("Insert ORG 100h".to_string(), "#make_com#\nname \"a\"\norg 100h\nmov ax, 1\nret\n".to_string())]);
    for ok in ["data segment\nends\nmov ax, 1\nret", "#make_bin#\nmov ax, 1\nhlt", "; org\norg 100h\nret", "", "x db 1"] {
        assert!(fixes(ok, 0).is_empty(), "{ok:?} {:?}", fixes(ok, 0));
    }
}

#[test]
fn fix_for_missing_ret() {
    let f = fixes("org 100h\r\nmov ax, 1 ; \u{131}\u{1F600}\r\nmsg db 'ret'\r\n", 0);
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].1, "org 100h\r\nmov ax, 1 ; \u{131}\u{1F600}\r\nret\r\nmsg db 'ret'\r\n");
    let f = fixes("org 100h\ncall p\nret\np proc\n inc ax\np endp\n", 4);
    assert_eq!(f.len(), 1, "{f:?}");
    assert_eq!(f[0].1, "org 100h\ncall p\nret\np proc\n inc ax\nret\np endp\n");
    for end in ["int 20h", "mov ah, 4ch\nint 21h", "mov ax, 4C00h\nint 21h", "hlt", "jmp $", "ret"] {
        assert!(fixes(&format!("org 100h\nnop\n{end}\nx db 1\n"), 0).is_empty(), "{end}");
    }
}

#[test]
fn fix_for_operand_size() {
    let on_line = |l: &str| -> Vec<String> {
        let text = format!("org 100h\n{l}\nret\n");
        fixes(&text, 1).into_iter().map(|f| f.1.lines().nth(1).unwrap().to_string()).collect()
    };
    assert_eq!(on_line("mov [bx], 5"), ["mov byte ptr [bx], 5", "mov word ptr [bx], 5"]);
    assert_eq!(on_line("x: add es:[di], 300"), ["x: add word ptr es:[di], 300"]);
    assert_eq!(on_line("inc [si]").len(), 2);
    for ok in ["mov [bx], ax", "mov byte ptr [bx], 5", "mov cnt[bx], 5", "mov ax, [bx]", "push [bx]", "; mov [bx], 5", ""] {
        assert!(on_line(ok).is_empty(), "{ok}");
    }
}

#[test]
fn fix_for_macro_definition_goes_before_end() {
    let f = fixes("org 100h\nprint_num_uns\nret\nend\n", 0);
    assert_eq!(f, [("Insert DEFINE_PRINT_NUM_UNS".to_string(), "org 100h\nprint_num_uns\nret\nDEFINE_PRINT_NUM_UNS\nend\n".to_string())]);
}

fn note(method: &str, params: Value) -> Message {
    Message::Notification(Notification::new(method.into(), params))
}

#[test]
fn cancelled_requests_are_skipped_and_edits_share_one_diagnostics_run() {
    let (server_side, client) = Connection::memory();
    let uri = "file:///tmp/a.asm";
    let req = |id: i32, method: &str, params: Value| Message::Request(Request::new(RequestId::from(id), method.into(), params));
    // Sent before the server starts, so all of it is waiting when the server looks.
    let edit = |v: i32, text: &str| {
        let at = json!({"line": 1, "character": 0});
        note("textDocument/didChange", json!({"textDocument": {"uri": uri, "version": v},
            "contentChanges": [{"range": {"start": at, "end": at}, "text": text}]}))
    };
    let hover = json!({"textDocument": {"uri": uri}, "position": {"line": 0, "character": 1}});
    for m in [
        req(1, "initialize", json!({"capabilities": {}})),
        note("initialized", json!({})),
        note("textDocument/didOpen", json!({"textDocument": {"uri": uri, "languageId": "asm", "version": 1, "text": "org 100h\nret\n"}})),
        edit(2, "c"),
        edit(3, "l"),
        req(2, "textDocument/hover", hover.clone()),
        req(3, "textDocument/hover", hover),
        note("$/cancelRequest", json!({"id": 2})),
        req(4, "shutdown", Value::Null),
    ] {
        client.sender.send(m).unwrap();
    }
    let t = std::thread::spawn(move || server::run_connection(&server_side, Locale::En).unwrap());
    let mut versions = Vec::new();
    let mut answers = Vec::new();
    while versions.last() != Some(&3) || answers.len() < 4 {
        match client.receiver.recv_timeout(std::time::Duration::from_secs(10)).unwrap() {
            Message::Notification(n) => versions.push(n.params["version"].as_i64().unwrap()),
            Message::Response(r) => answers.push((r.id.to_string(), r.error.map(|e| e.code))),
            Message::Request(_) => unreachable!(),
        }
    }
    client.sender.send(note("exit", Value::Null)).unwrap();
    t.join().unwrap();
    assert_eq!(versions.first(), Some(&1));
    assert!(versions.len() <= 3, "{versions:?}");
    assert!(answers.contains(&("3".into(), None)), "{answers:?}");
    let cancelled = answers.iter().find(|a| a.0 == "2").unwrap();
    assert!(matches!(cancelled.1, None | Some(-32800)), "{answers:?}");
}

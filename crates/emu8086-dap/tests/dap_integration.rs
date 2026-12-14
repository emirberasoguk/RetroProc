use std::io::Cursor;

use serde_json::{json, Value};

fn frame(v: Value) -> String {
    let s = serde_json::to_string(&v).unwrap();
    format!("Content-Length: {}\r\n\r\n{}", s.len(), s)
}

fn parse_frames(raw: &[u8]) -> Vec<Value> {
    let mut out = Vec::new();
    let mut pos = 0usize;
    while pos < raw.len() {
        let rest = &raw[pos..];
        let Some(hdr_end) = rest.windows(4).position(|w| w == b"\r\n\r\n") else {
            break;
        };
        let hdr = std::str::from_utf8(&rest[..hdr_end]).unwrap();
        let len: usize = hdr
            .lines()
            .find_map(|l| l.strip_prefix("Content-Length:"))
            .unwrap()
            .trim()
            .parse()
            .unwrap();
        let body_start = pos + hdr_end + 4;
        let body_end = body_start + len;
        out.push(serde_json::from_slice(&raw[body_start..body_end]).unwrap());
        pos = body_end;
    }
    out
}

#[test]
fn dap_end_to_end_launch_step_stepback_memory_and_disassemble() {
    let tmp = std::env::temp_dir().join("emu8086_dap_test.asm");
    std::fs::write(&tmp, "org 100h\nmov ax, 1234h\nmov bx, 5\nhlt\n").unwrap();

    let mut input = String::new();
    input.push_str(&frame(json!({"seq":1,"type":"request","command":"initialize"})));
    input.push_str(&frame(json!({"seq":2,"type":"request","command":"launch","arguments":{"program":tmp.to_string_lossy(),"stopOnEntry":true}})));
    input.push_str(&frame(json!({"seq":3,"type":"request","command":"setBreakpoints","arguments":{"breakpoints":[{"line":3}]}})));
    input.push_str(&frame(json!({"seq":4,"type":"request","command":"configurationDone"})));
    input.push_str(&frame(json!({"seq":5,"type":"request","command":"next"})));
    input.push_str(&frame(json!({"seq":6,"type":"request","command":"variables","arguments":{"variablesReference":1}})));
    input.push_str(&frame(json!({"seq":7,"type":"request","command":"stepBack"})));
    input.push_str(&frame(json!({"seq":8,"type":"request","command":"readMemory","arguments":{"memoryReference":"0700:0100","count":4}})));
    input.push_str(&frame(json!({"seq":9,"type":"request","command":"disassemble","arguments":{"memoryReference":"0700:0100","instructionCount":2}})));
    input.push_str(&frame(json!({"seq":10,"type":"request","command":"disconnect"})));

    let mut reader = Cursor::new(input.into_bytes());
    let mut output = Vec::new();
    emu8086_dap::server::run_dap(&mut reader, &mut output).unwrap();

    let msgs = parse_frames(&output);
    let vars_resp = msgs
        .iter()
        .find(|m| m["command"] == "variables" && m["type"] == "response")
        .unwrap();
    let ax_val = vars_resp["body"]["variables"][0]["value"].as_str().unwrap();
    assert!(ax_val.contains("1234h"), "expected AX=1234h, got {}", ax_val);

    let dis_resp = msgs
        .iter()
        .find(|m| m["command"] == "disassemble" && m["type"] == "response")
        .unwrap();
    assert_eq!(dis_resp["body"]["instructions"].as_array().unwrap().len(), 2);

    let _ = std::fs::remove_file(tmp);
}

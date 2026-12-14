use std::io::{self, BufRead, Read, Write};

use emu8086_core::assembler::assemble;
use emu8086_core::cpu::disassembler::disassemble_range;
use emu8086_core::cpu::Cpu8086;
use emu8086_core::types::{phys_addr, AssemblerResult, CpuStatus};
use serde_json::{json, Value};

#[derive(Default)]
pub struct DapSession {
    pub cpu: Cpu8086,
    pub asm: Option<AssemblerResult>,
    pub program_path: Option<String>,
    pub stop_on_entry: bool,
    pub seq: i64,
}

impl DapSession {
    fn next_seq(&mut self) -> i64 {
        self.seq += 1;
        self.seq
    }

    fn send_msg<W: Write>(&mut self, w: &mut W, msg: &Value) -> io::Result<()> {
        let body = serde_json::to_string(msg)?;
        write!(w, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
        w.flush()
    }

    fn send_resp<W: Write>(
        &mut self,
        w: &mut W,
        req_seq: i64,
        command: &str,
        body: Value,
    ) -> io::Result<()> {
        let seq = self.next_seq();
        self.send_msg(
            w,
            &json!({
                "seq": seq,
                "type": "response",
                "request_seq": req_seq,
                "success": true,
                "command": command,
                "body": body
            }),
        )
    }

    fn send_err<W: Write>(
        &mut self,
        w: &mut W,
        req_seq: i64,
        command: &str,
        message: &str,
    ) -> io::Result<()> {
        let seq = self.next_seq();
        self.send_msg(
            w,
            &json!({
                "seq": seq,
                "type": "response",
                "request_seq": req_seq,
                "success": false,
                "command": command,
                "message": message
            }),
        )
    }

    fn send_event<W: Write>(&mut self, w: &mut W, event: &str, body: Value) -> io::Result<()> {
        let seq = self.next_seq();
        self.send_msg(
            w,
            &json!({
                "seq": seq,
                "type": "event",
                "event": event,
                "body": body
            }),
        )
    }

    fn reg_by_name(&self, name: &str) -> Option<u16> {
        let r = &self.cpu.regs;
        Some(match name.to_ascii_uppercase().as_str() {
            "AX" => r.ax,
            "BX" => r.bx,
            "CX" => r.cx,
            "DX" => r.dx,
            "SP" => r.sp,
            "BP" => r.bp,
            "SI" => r.si,
            "DI" => r.di,
            "CS" => r.cs,
            "DS" => r.ds,
            "ES" => r.es,
            "SS" => r.ss,
            "IP" => r.ip,
            "FLAGS" => r.flags,
            _ => return None,
        })
    }

    fn set_reg_by_name(&mut self, name: &str, val: u16) -> bool {
        let r = &mut self.cpu.regs;
        match name.to_ascii_uppercase().as_str() {
            "AX" => r.ax = val,
            "BX" => r.bx = val,
            "CX" => r.cx = val,
            "DX" => r.dx = val,
            "SP" => r.sp = val,
            "BP" => r.bp = val,
            "SI" => r.si = val,
            "DI" => r.di = val,
            "CS" => r.cs = val,
            "DS" => r.ds = val,
            "ES" => r.es = val,
            "SS" => r.ss = val,
            "IP" => r.ip = val,
            "FLAGS" => r.flags = val,
            _ => return false,
        }
        true
    }
}

fn parse_num_u16(s: &str) -> Option<u16> {
    let t = s.trim();
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return u16::from_str_radix(h, 16).ok();
    }
    if let Some(h) = t.strip_suffix('h').or_else(|| t.strip_suffix('H')) {
        return u16::from_str_radix(h, 16).ok();
    }
    t.parse::<u16>().ok()
}

fn flag_mask(name: &str) -> Option<u16> {
    Some(match name.to_ascii_uppercase().as_str() {
        "CF" => 0x0001,
        "PF" => 0x0004,
        "AF" => 0x0010,
        "ZF" => 0x0040,
        "SF" => 0x0080,
        "TF" => 0x0100,
        "IF" => 0x0200,
        "DF" => 0x0400,
        "OF" => 0x0800,
        _ => return None,
    })
}

fn parse_seg_off_ref(raw: &str) -> Option<(u16, u16)> {
    let (seg_s, off_s) = raw.trim().split_once(':')?;
    Some((parse_num_u16(seg_s)?, parse_num_u16(off_s)?))
}

fn parse_mem_ref(raw: &str) -> Option<usize> {
    let t = raw.trim();
    if let Some((seg, off)) = parse_seg_off_ref(t) {
        return Some(phys_addr(seg, off));
    }
    if let Some(h) = t.strip_prefix("0x").or_else(|| t.strip_prefix("0X")) {
        return usize::from_str_radix(h, 16).ok();
    }
    if let Some(h) = t.strip_suffix('h').or_else(|| t.strip_suffix('H')) {
        return usize::from_str_radix(h, 16).ok();
    }
    t.parse::<usize>().ok()
}

pub fn run_dap<R: BufRead + Read, W: Write>(reader: &mut R, writer: &mut W) -> io::Result<()> {
    let mut sess = DapSession::default();
    while let Some(msg) = read_dap_message(reader) {
        let req_seq = msg["seq"].as_i64().unwrap_or(0);
        let cmd = msg["command"].as_str().unwrap_or("");
        let args = &msg["arguments"];

        match cmd {
            "initialize" => {
                sess.send_resp(
                    writer,
                    req_seq,
                    cmd,
                    json!({
                        "supportsConfigurationDoneRequest": true,
                        "supportsStepBack": true,
                        "supportsReadMemoryRequest": true,
                        "supportsWriteMemoryRequest": true,
                        "supportsDisassembleRequest": true,
                        "supportsSetVariable": true,
                        "supportsEvaluateForHovers": true
                    }),
                )?;
                sess.send_event(writer, "initialized", json!({}))?;
            }
            "launch" => {
                let Some(prog) = args["program"].as_str() else {
                    sess.send_err(writer, req_seq, cmd, "Missing 'program' argument")?;
                    continue;
                };
                let src = match std::fs::read_to_string(prog) {
                    Ok(s) => s,
                    Err(e) => {
                        sess.send_err(writer, req_seq, cmd, &format!("Read error: {}", e))?;
                        continue;
                    }
                };
                let res = assemble(&src);
                if !res.ok {
                    let msg = res
                        .errors
                        .first()
                        .map(|e| format!("Line {}: {}", e.line, e.message))
                        .unwrap_or_else(|| "Assembly failed".into());
                    sess.send_err(writer, req_seq, cmd, &msg)?;
                    continue;
                }
                sess.cpu = Cpu8086::new();
                sess.cpu.load_program(&res);
                sess.asm = Some(res);
                sess.program_path = Some(prog.to_string());
                sess.stop_on_entry = args["stopOnEntry"].as_bool().unwrap_or(true);
                sess.send_resp(writer, req_seq, cmd, json!({}))?;
            }
            "setBreakpoints" => {
                sess.cpu.breakpoints.clear();
                let mut verified = Vec::new();
                if let Some(bps) = args["breakpoints"].as_array() {
                    for bp in bps {
                        let line = bp["line"].as_u64().unwrap_or(0) as usize;
                        let addr_opt = sess
                            .asm
                            .as_ref()
                            .and_then(|r| r.line_to_addr.get(&line).copied());
                        if let Some(addr) = addr_opt {
                            sess.cpu.breakpoints.insert(addr as usize);
                            verified.push(json!({ "verified": true, "line": line }));
                        } else {
                            verified.push(json!({ "verified": false, "line": line }));
                        }
                    }
                }
                sess.send_resp(writer, req_seq, cmd, json!({ "breakpoints": verified }))?;
            }
            "configurationDone" => {
                sess.send_resp(writer, req_seq, cmd, json!({}))?;
                if sess.stop_on_entry {
                    sess.send_event(
                        writer,
                        "stopped",
                        json!({ "reason": "entry", "threadId": 1 }),
                    )?;
                } else {
                    let res = sess.cpu.run_batch(100_000);
                    let reason = if res.status == CpuStatus::Halted {
                        "terminated"
                    } else if res.status == CpuStatus::Error {
                        "exception"
                    } else {
                        "breakpoint"
                    };
                    if reason == "terminated" {
                        sess.send_event(writer, "terminated", json!({}))?;
                    } else {
                        sess.send_event(
                            writer,
                            "stopped",
                            json!({ "reason": reason, "threadId": 1 }),
                        )?;
                    }
                }
            }
            "threads" => {
                sess.send_resp(
                    writer,
                    req_seq,
                    cmd,
                    json!({ "threads": [{ "id": 1, "name": "8086 Main" }] }),
                )?;
            }
            "stackTrace" => {
                let p = phys_addr(sess.cpu.regs.cs, sess.cpu.regs.ip) as u32;
                let mapped_line = sess
                    .asm
                    .as_ref()
                    .and_then(|r| r.addr_to_line.get(&p).copied());
                let mut frame = json!({
                    "id": 1,
                    "name": format!("{:04X}:{:04X}", sess.cpu.regs.cs, sess.cpu.regs.ip),
                    "line": mapped_line.unwrap_or(0),
                    "column": if mapped_line.is_some() { 1 } else { 0 },
                    "instructionPointerReference": format!("0x{:05X}", p)
                });
                if mapped_line.is_some() {
                    if let Some(path) = sess.program_path.as_ref() {
                        frame["source"] = json!({ "path": path });
                    }
                }
                let start_frame = args["startFrame"].as_u64().unwrap_or(0) as usize;
                let take_n = match args["levels"].as_u64() {
                    None | Some(0) => usize::MAX,
                    Some(n) => n as usize,
                };
                let frames: Vec<Value> = if start_frame == 0 && take_n > 0 {
                    vec![frame]
                } else {
                    vec![]
                };
                sess.send_resp(
                    writer,
                    req_seq,
                    cmd,
                    json!({
                        "stackFrames": frames,
                        "totalFrames": 1
                    }),
                )?;
            }
            "scopes" => {
                sess.send_resp(
                    writer,
                    req_seq,
                    cmd,
                    json!({
                        "scopes": [
                            { "name": "Registers", "variablesReference": 1, "expensive": false },
                            { "name": "Segments", "variablesReference": 2, "expensive": false },
                            { "name": "Flags", "variablesReference": 3, "expensive": false }
                        ]
                    }),
                )?;
            }
            "variables" => {
                let vref = args["variablesReference"].as_i64().unwrap_or(1);
                let r = &sess.cpu.regs;
                let vars = match vref {
                    1 => vec![
                        ("AX", r.ax),
                        ("BX", r.bx),
                        ("CX", r.cx),
                        ("DX", r.dx),
                        ("SP", r.sp),
                        ("BP", r.bp),
                        ("SI", r.si),
                        ("DI", r.di),
                        ("IP", r.ip),
                        ("FLAGS", r.flags),
                    ]
                    .into_iter()
                    .map(|(n, v)| json!({ "name": n, "value": format!("{:04X}h ({})", v, v), "variablesReference": 0 }))
                    .collect::<Vec<_>>(),
                    2 => vec![("CS", r.cs), ("DS", r.ds), ("ES", r.es), ("SS", r.ss)]
                        .into_iter()
                        .map(|(n, v)| json!({ "name": n, "value": format!("{:04X}h", v), "variablesReference": 0 }))
                        .collect::<Vec<_>>(),
                    3 => vec![
                        ("CF", (r.flags & 0x0001) != 0),
                        ("PF", (r.flags & 0x0004) != 0),
                        ("AF", (r.flags & 0x0010) != 0),
                        ("ZF", (r.flags & 0x0040) != 0),
                        ("SF", (r.flags & 0x0080) != 0),
                        ("TF", (r.flags & 0x0100) != 0),
                        ("IF", (r.flags & 0x0200) != 0),
                        ("DF", (r.flags & 0x0400) != 0),
                        ("OF", (r.flags & 0x0800) != 0),
                    ]
                    .into_iter()
                    .map(|(n, b)| json!({ "name": n, "value": if b { "1" } else { "0" }, "variablesReference": 0 }))
                    .collect::<Vec<_>>(),
                    _ => vec![],
                };
                sess.send_resp(writer, req_seq, cmd, json!({ "variables": vars }))?;
            }
            "setVariable" => {
                let name = args["name"].as_str().unwrap_or("");
                let val_s = args["value"].as_str().unwrap_or("");
                if let Some(mask) = flag_mask(name) {
                    let bit = match val_s.trim().to_ascii_lowercase().as_str() {
                        "1" | "true" => Some(true),
                        "0" | "false" => Some(false),
                        _ => None,
                    };
                    if let Some(b) = bit {
                        if b {
                            sess.cpu.regs.flags |= mask;
                        } else {
                            sess.cpu.regs.flags &= !mask;
                        }
                        sess.send_resp(
                            writer,
                            req_seq,
                            cmd,
                            json!({ "value": if b { "1" } else { "0" } }),
                        )?;
                        continue;
                    }
                } else if let Some(v) = parse_num_u16(val_s) {
                    if sess.set_reg_by_name(name, v) {
                        sess.send_resp(
                            writer,
                            req_seq,
                            cmd,
                            json!({ "value": format!("{:04X}h ({})", v, v) }),
                        )?;
                        continue;
                    }
                }
                sess.send_err(writer, req_seq, cmd, "Invalid register or value")?;
            }
            "evaluate" => {
                let expr = args["expression"].as_str().unwrap_or("").trim();
                if let Some(v) = sess.reg_by_name(expr) {
                    sess.send_resp(
                        writer,
                        req_seq,
                        cmd,
                        json!({ "result": format!("{:04X}h ({})", v, v), "variablesReference": 0 }),
                    )?;
                } else {
                    sess.send_resp(
                        writer,
                        req_seq,
                        cmd,
                        json!({ "result": "undefined", "variablesReference": 0 }),
                    )?;
                }
            }
            "next" => {
                let res = sess.cpu.step_over();
                sess.send_resp(writer, req_seq, cmd, json!({}))?;
                if res.status == CpuStatus::Halted {
                    sess.send_event(writer, "terminated", json!({}))?;
                } else {
                    sess.send_event(writer, "stopped", json!({ "reason": "step", "threadId": 1 }))?;
                }
            }
            "stepIn" => {
                let res = sess.cpu.step();
                sess.send_resp(writer, req_seq, cmd, json!({}))?;
                if res.status == CpuStatus::Halted {
                    sess.send_event(writer, "terminated", json!({}))?;
                } else {
                    sess.send_event(writer, "stopped", json!({ "reason": "step", "threadId": 1 }))?;
                }
            }
            "stepBack" => {
                if sess.cpu.step_back() {
                    sess.send_resp(writer, req_seq, cmd, json!({}))?;
                    sess.send_event(writer, "stopped", json!({ "reason": "step", "threadId": 1 }))?;
                } else {
                    sess.send_err(writer, req_seq, cmd, "Cannot step back: no history available")?;
                }
            }
            "continue" => {
                let res = sess.cpu.run_batch(100_000);
                sess.send_resp(writer, req_seq, cmd, json!({ "allThreadsContinued": true }))?;
                if res.status == CpuStatus::Halted {
                    sess.send_event(writer, "terminated", json!({}))?;
                } else {
                    let reason = if res.status == CpuStatus::Error {
                        "exception"
                    } else {
                        "breakpoint"
                    };
                    sess.send_event(
                        writer,
                        "stopped",
                        json!({ "reason": reason, "threadId": 1 }),
                    )?;
                }
            }
            "pause" => {
                sess.send_resp(writer, req_seq, cmd, json!({}))?;
                sess.send_event(writer, "stopped", json!({ "reason": "pause", "threadId": 1 }))?;
            }
            "readMemory" => {
                let Some(mref) = args["memoryReference"].as_str() else {
                    sess.send_err(writer, req_seq, cmd, "Missing memoryReference")?;
                    continue;
                };
                let Some(raw_base) = parse_mem_ref(mref) else {
                    sess.send_err(writer, req_seq, cmd, "Invalid memoryReference")?;
                    continue;
                };
                let offset = args["offset"].as_i64().unwrap_or(0);
                let base = (raw_base as i64 + offset).rem_euclid(sess.cpu.ram.len() as i64) as usize;
                let count = (args["count"].as_u64().unwrap_or(16) as usize).min(4096);
                let mut bytes = Vec::with_capacity(count);
                for i in 0..count {
                    bytes.push(sess.cpu.ram[(base + i) % sess.cpu.ram.len()]);
                }
                let b64 = base64_encode(&bytes);
                sess.send_resp(
                    writer,
                    req_seq,
                    cmd,
                    json!({ "address": format!("0x{:05X}", base), "data": b64 }),
                )?;
            }
            "writeMemory" => {
                let Some(mref) = args["memoryReference"].as_str() else {
                    sess.send_err(writer, req_seq, cmd, "Missing memoryReference")?;
                    continue;
                };
                let Some(raw_base) = parse_mem_ref(mref) else {
                    sess.send_err(writer, req_seq, cmd, "Invalid memoryReference")?;
                    continue;
                };
                let offset = args["offset"].as_i64().unwrap_or(0);
                let base = (raw_base as i64 + offset).rem_euclid(sess.cpu.ram.len() as i64) as usize;
                let data_b64 = args["data"].as_str().unwrap_or("");
                let bytes = base64_decode(data_b64);
                for (i, b) in bytes.iter().enumerate() {
                    let idx = (base + i) % sess.cpu.ram.len();
                    sess.cpu.ram[idx] = *b;
                }
                sess.send_resp(
                    writer,
                    req_seq,
                    cmd,
                    json!({ "bytesWritten": bytes.len() }),
                )?;
            }
            "disassemble" => {
                let Some(mref) = args["memoryReference"].as_str() else {
                    sess.send_err(writer, req_seq, cmd, "Missing memoryReference")?;
                    continue;
                };
                let Some(raw_base) = parse_mem_ref(mref) else {
                    sess.send_err(writer, req_seq, cmd, "Invalid memoryReference")?;
                    continue;
                };
                let offset = args["offset"].as_i64().unwrap_or(0);
                let count = (args["instructionCount"].as_u64().unwrap_or(16) as usize).min(64);
                let (seg, off) = if let Some((s, o)) = parse_seg_off_ref(mref) {
                    (s, o.wrapping_add(offset as i16 as u16))
                } else {
                    let addr = (raw_base as i64 + offset).rem_euclid(sess.cpu.ram.len() as i64) as usize;
                    if (0xFFFF0..=0x10FFEF).contains(&addr) {
                        (0xFFFFu16, (addr - 0xFFFF0) as u16)
                    } else {
                        (((addr >> 4) & 0xFFFF) as u16, (addr & 0x0F) as u16)
                    }
                };
                let list = disassemble_range(&sess.cpu.ram, seg, off, count);
                let instrs: Vec<Value> = list
                    .into_iter()
                    .map(|ins| {
                        let bytes_s: String = ins
                            .bytes
                            .iter()
                            .map(|b| format!("{:02X}", b))
                            .collect::<Vec<_>>()
                            .join(" ");
                        json!({
                            "address": format!("0x{:05X}", ins.phys_addr),
                            "instructionBytes": bytes_s,
                            "instruction": ins.text
                        })
                    })
                    .collect();
                sess.send_resp(writer, req_seq, cmd, json!({ "instructions": instrs }))?;
            }
            "disconnect" | "terminate" => {
                sess.send_resp(writer, req_seq, cmd, json!({}))?;
                break;
            }
            _ => {
                sess.send_resp(writer, req_seq, cmd, json!({}))?;
            }
        }
    }
    Ok(())
}

fn read_dap_message<R: BufRead + Read>(reader: &mut R) -> Option<Value> {
    let mut content_len: usize = 0;
    loop {
        let mut line = String::new();
        let n = reader.read_line(&mut line).ok()?;
        if n == 0 {
            return None;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(rest) = trimmed.strip_prefix("Content-Length:") {
            content_len = rest.trim().parse::<usize>().ok()?;
        }
    }
    if content_len == 0 {
        return None;
    }
    let mut buf = vec![0u8; content_len];
    reader.read_exact(&mut buf).ok()?;
    serde_json::from_slice(&buf).ok()
}

fn base64_encode(input: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in input.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = if chunk.len() > 1 { chunk[1] as u32 } else { 0 };
        let b2 = if chunk.len() > 2 { chunk[2] as u32 } else { 0 };
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { TABLE[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { TABLE[(n & 63) as usize] as char } else { '=' });
    }
    out
}

fn base64_decode(input: &str) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = 0u32;
    let mut bits = 0u8;
    for b in input.bytes() {
        let v = match b {
            b'A'..=b'Z' => b - b'A',
            b'a'..=b'z' => b - b'a' + 26,
            b'0'..=b'9' => b - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            b'=' => break,
            _ => continue,
        };
        buf = (buf << 6) | (v as u32);
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push(((buf >> bits) & 0xFF) as u8);
        }
    }
    out
}

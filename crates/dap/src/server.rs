//! DAP server: one client at a time, one program at a time. A reader thread hands over the
//! requests, so `pause` is seen while the program runs in small slices.

use std::collections::{BTreeMap, VecDeque};
use std::io::{self, BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

use retroproc_core::assembler::assemble;
use retroproc_core::cpu::breakpoints::{code_lines, nearest_code_line, BreakpointRule, Goal, Stop};
use retroproc_core::cpu::disassembler::disassemble_range;
use retroproc_core::cpu::expr::{parse_mem_ref, Place};
use retroproc_core::cpu::Cpu8086;
use retroproc_core::types::{phys_addr, AssemblerResult};
use serde_json::{json, Value};

/// Instructions between two looks at the request queue.
const SLICE: usize = 2000;
const MAX_MESSAGE: usize = 16 << 20;
/// The keyboard buffer of the emulated BIOS.
const KEY_BUFFER: usize = 32;
/// Words shown in the Stack scope.
const STACK_WORDS: usize = 32;
const KEY_HINT: &str = "The program waits for a key. Type `input <text>` in the debug console (\\n is Enter), then continue.";

const REGISTERS: i64 = 1;
const SEGMENTS: i64 = 2;
const FLAGS: i64 = 3;
const STACK: i64 = 4;
const VARIABLES: i64 = 5;

struct Program {
    asm: AssemblerResult,
    /// Unknown for a state file attached without `program`.
    path: Option<PathBuf>,
    lines: BTreeMap<usize, usize>,
    /// Launch arguments, for `restart`.
    args: Value,
}

struct SourceBp {
    id: i64,
    line: usize,
    rule: BreakpointRule,
}

/// The program being debugged. Over TCP it can outlive a client (`attach`).
#[derive(Default)]
pub struct Session {
    cpu: Cpu8086,
    prog: Option<Program>,
    bps: Vec<SourceBp>,
    next_bp_id: i64,
    /// What the running program runs towards; `None` while it is stopped.
    goal: Option<Goal>,
    /// The client started the program itself, so it ends with the client.
    launched: bool,
    configured: bool,
    stop_on_entry: bool,
    no_debug: bool,
    ended: bool,
    /// Keyboard input that did not fit in the BIOS buffer yet.
    input: VecDeque<u8>,
    /// Length of the program's output already sent.
    out_len: usize,
}

struct Conn<W: Write> {
    w: W,
    seq: i64,
}

impl<W: Write> Conn<W> {
    fn send(&mut self, mut msg: Value) -> io::Result<()> {
        self.seq += 1;
        msg["seq"] = self.seq.into();
        let body = msg.to_string();
        write!(self.w, "Content-Length: {}\r\n\r\n{}", body.len(), body)?;
        self.w.flush()
    }

    fn reply(&mut self, req: &Value, result: Result<Value, String>) -> io::Result<()> {
        let mut msg = json!({
            "type": "response",
            "request_seq": req["seq"],
            "command": req["command"],
            "success": result.is_ok(),
        });
        match result {
            Ok(body) => msg["body"] = body,
            Err(text) => {
                msg["message"] = text.clone().into();
                msg["body"] = json!({ "error": { "id": 1, "format": text.replace(['{', '}'], "'"), "showUser": true } });
            }
        }
        self.send(msg)
    }

    fn event(&mut self, event: &str, body: Value) -> io::Result<()> {
        self.send(json!({ "type": "event", "event": event, "body": body }))
    }

    fn output(&mut self, category: &str, text: &str) -> io::Result<()> {
        self.event("output", json!({ "category": category, "output": text }))
    }

    fn stopped(&mut self, reason: &str, text: Option<String>) -> io::Result<()> {
        let mut body = json!({ "reason": reason, "threadId": 1, "allThreadsStopped": true });
        if let Some(t) = text {
            body["description"] = t.clone().into();
            body["text"] = t.into();
        }
        self.event("stopped", body)
    }
}

/// Serves one client. Returns whether the server should wait for another one.
fn run_client<W: Write>(s: &mut Session, requests: &Receiver<Value>, w: W) -> io::Result<bool> {
    let mut c = Conn { w, seq: 0 };
    loop {
        let req = if s.goal.is_some() {
            match requests.try_recv() {
                Ok(r) => Some(r),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => return Ok(s.detach(&Value::Null)),
            }
        } else {
            match requests.recv() {
                Ok(r) => Some(r),
                Err(_) => return Ok(s.detach(&Value::Null)),
            }
        };
        let Some(req) = req else {
            s.run_slice(&mut c)?;
            continue;
        };
        if req["command"] == "disconnect" {
            let keep = s.detach(&req["arguments"]);
            c.reply(&req, Ok(json!({})))?;
            return Ok(keep);
        }
        s.handle(&mut c, &req)?;
    }
}

/// Serves a single client over a pipe (stdin and stdout).
pub fn run_dap<R: BufRead + Send + 'static, W: Write>(reader: R, writer: W) -> io::Result<()> {
    run_client(&mut Session::default(), &read_requests(reader), writer).map(|_| ())
}

/// Serves clients one after another until one ends the program instead of detaching from it.
pub fn serve(listener: &TcpListener, mut session: Session) -> io::Result<()> {
    loop {
        let (stream, _) = listener.accept()?;
        stream.set_nodelay(true)?;
        let requests = read_requests(BufReader::new(stream.try_clone()?));
        let keep = run_client(&mut session, &requests, &stream);
        let _ = stream.shutdown(Shutdown::Both); // also ends the reader thread
        match keep {
            Ok(true) => {}
            Ok(false) => return Ok(()),
            // The client went away while something was sent to it.
            Err(_) if session.detach(&Value::Null) => {}
            Err(_) => return Ok(()),
        }
    }
}

fn read_requests<R: BufRead + Send + 'static>(mut reader: R) -> Receiver<Value> {
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        while let Some(msg) = read_dap_message(&mut reader) {
            let last = msg["command"] == "disconnect";
            if tx.send(msg).is_err() || last {
                break;
            }
        }
    });
    rx
}

fn read_source(path: &Path) -> Result<String, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    // Old sources are not UTF-8; their non-ASCII characters are comments and messages.
    Ok(String::from_utf8(bytes).unwrap_or_else(|e| e.into_bytes().into_iter().map(char::from).collect()))
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

fn text<'a>(v: &'a Value, key: &str) -> &'a str {
    v[key].as_str().unwrap_or("")
}

impl Session {
    /// A session with `program` loaded and waiting for a client to attach.
    pub fn with_program(program: &Path) -> Result<Self, String> {
        let mut s = Session::default();
        s.load(&json!({ "program": program }))?;
        Ok(s)
    }

    /// Reads, assembles and loads the program. The old one stays when that fails.
    fn load(&mut self, args: &Value) -> Result<(), String> {
        let program = args["program"].as_str().ok_or("Missing 'program' argument")?;
        let path = Path::new(text(args, "cwd")).join(program);
        let asm = assemble(&read_source(&path)?);
        if !asm.ok {
            return Err(match asm.errors.first() {
                Some(e) => format!("Line {}: {}", e.line, e.message),
                None => "Assembly failed".into(),
            });
        }
        self.cpu = Cpu8086::new();
        self.cpu.load_program(&asm);
        let cli: Vec<&str> = match &args["args"] {
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            v => v.as_str().into_iter().collect(),
        };
        if !cli.is_empty() {
            self.cpu.set_command_line_args(&cli.join(" "));
        }
        self.input = text(args, "input").bytes().collect();
        self.feed_keys();
        self.stop_on_entry = args["stopOnEntry"].as_bool().unwrap_or(true);
        self.no_debug = args["noDebug"].as_bool().unwrap_or(false);
        self.prog = Some(Program { lines: code_lines(&asm), asm, path: Some(path), args: args.clone() });
        self.started();
        Ok(())
    }

    fn started(&mut self) {
        self.goal = None;
        self.ended = false;
        self.out_len = 0;
    }

    /// Attaches to the program a previous client left, to the one given on the command line, or to
    /// a state file saved by the emulator window.
    fn attach(&mut self, args: &Value) -> Result<(), String> {
        if let Some(state) = args["state"].as_str() {
            let mut cpu = Cpu8086::new();
            cpu.load_state_file(&Path::new(text(args, "cwd")).join(state))?;
            let asm = cpu.loaded_program().cloned().ok_or("The state file has no program")?;
            cpu.retain_breakpoints(|_| false);
            self.cpu = cpu;
            let path = args["program"].as_str().map(|p| Path::new(text(args, "cwd")).join(p));
            self.prog = Some(Program { lines: code_lines(&asm), asm, path, args: args.clone() });
            self.started();
            self.out_len = self.cpu.screen.stdout_log.len();
        }
        if self.prog.is_none() {
            return Err("No program to attach to. Start `retroproc-dap --port <n> <file.asm>`, or pass 'state'.".into());
        }
        self.stop_on_entry = true;
        Ok(())
    }

    fn restart(&mut self, args: &Value) -> Result<(), String> {
        let prog = self.prog.as_ref().ok_or("No program is loaded")?;
        let args = if args["arguments"]["program"].is_string() { args["arguments"].clone() } else { prog.args.clone() };
        if args["program"].is_string() && !args["state"].is_string() {
            return self.load(&args);
        }
        self.cpu.reload();
        self.started();
        Ok(())
    }

    /// Ends the client's session. True when there is something left to wait for: the program it
    /// attached to, or a first real client (a port scan must not end the server).
    fn detach(&mut self, args: &Value) -> bool {
        self.goal = None;
        self.configured = false;
        self.bps.clear();
        self.cpu.retain_breakpoints(|_| false);
        let launched = std::mem::take(&mut self.launched);
        !args["terminateDebuggee"].as_bool().unwrap_or(launched) && !self.ended
    }

    fn feed_keys(&mut self) {
        while self.cpu.key_queue.len() < KEY_BUFFER {
            let Some(b) = self.input.pop_front() else { break };
            self.cpu.push_key(if b == b'\n' { 0x0D } else { b }, 0);
        }
    }

    /// Puts the client's breakpoints into the CPU and returns them as DAP breakpoints.
    fn apply_breakpoints(&mut self) -> Vec<Value> {
        self.cpu.retain_breakpoints(|_| false);
        let mut out = Vec::new();
        for bp in &self.bps {
            let placed = match &self.prog {
                None => Err("The program is not loaded yet".to_string()),
                Some(p) => nearest_code_line(&p.lines, bp.line)
                    .ok_or_else(|| "No instruction on or after this line".to_string())
                    .and_then(|at| self.cpu.check_rule(&bp.rule).map(|()| at)),
            };
            out.push(match placed {
                Ok((line, addr)) => {
                    if !self.no_debug {
                        self.cpu.set_breakpoint(addr, bp.rule.clone());
                    }
                    json!({ "id": bp.id, "verified": true, "line": line })
                }
                Err(message) => json!({ "id": bp.id, "verified": false, "line": bp.line, "message": message }),
            });
        }
        out
    }

    fn set_breakpoints(&mut self, args: &Value) -> Value {
        let wanted = args["breakpoints"].as_array().cloned().unwrap_or_default();
        let other = match (args["source"]["path"].as_str(), self.prog.as_ref().and_then(|p| p.path.as_ref())) {
            (Some(a), Some(b)) => !same_file(Path::new(a), b),
            _ => false,
        };
        if other {
            let refuse = |b: &Value| json!({ "verified": false, "line": b["line"], "message": "Not the program being debugged" });
            return json!({ "breakpoints": wanted.iter().map(refuse).collect::<Vec<_>>() });
        }
        self.bps.clear();
        for b in &wanted {
            self.next_bp_id += 1;
            self.bps.push(SourceBp {
                id: self.next_bp_id,
                line: b["line"].as_u64().unwrap_or(0) as usize,
                rule: BreakpointRule {
                    condition: text(b, "condition").into(),
                    hits: text(b, "hitCondition").into(),
                    log: text(b, "logMessage").into(),
                },
            });
        }
        json!({ "breakpoints": self.apply_breakpoints() })
    }

    /// After launch and restart the breakpoints may sit on other lines.
    fn reapply_breakpoints<W: Write>(&mut self, c: &mut Conn<W>) -> io::Result<()> {
        for bp in self.apply_breakpoints() {
            c.event("breakpoint", json!({ "reason": "changed", "breakpoint": bp }))?;
        }
        Ok(())
    }

    /// First stop, or first run, of a program that was just loaded or attached to.
    fn start<W: Write>(&mut self, c: &mut Conn<W>) -> io::Result<()> {
        let hit = self.cpu.check_entry_breakpoint();
        self.send_output(c)?;
        if self.stop_on_entry && !self.no_debug {
            c.stopped("entry", None)
        } else if hit {
            let note = self.cpu.take_breakpoint_error();
            c.stopped("breakpoint", note)
        } else {
            self.goal = Some(Goal::Continue);
            Ok(())
        }
    }

    /// Sends what the program and the logpoints wrote since the last call.
    fn send_output<W: Write>(&mut self, c: &mut Conn<W>) -> io::Result<()> {
        for line in self.cpu.take_breakpoint_log() {
            c.output("console", &format!("{line}\n"))?;
        }
        let log = &self.cpu.screen.stdout_log;
        // Shorter after a step back.
        if let Some(new) = log.get(self.out_len..).filter(|n| !n.is_empty()) {
            c.output("stdout", new)?;
        }
        self.out_len = log.len();
        Ok(())
    }

    fn run_slice<W: Write>(&mut self, c: &mut Conn<W>) -> io::Result<()> {
        let Some(mut goal) = self.goal.take() else { return Ok(()) };
        let (stop, res) = self.cpu.run_goal(&mut goal, None, SLICE);
        self.send_output(c)?;
        match stop {
            Stop::Budget => self.goal = Some(goal),
            Stop::WaitingKey if !self.input.is_empty() => {
                self.feed_keys();
                self.goal = Some(goal);
            }
            Stop::WaitingKey => {
                c.output("console", &format!("{KEY_HINT}\n"))?;
                c.stopped("pause", Some("Waiting for a key".into()))?;
            }
            Stop::Goal => c.stopped("step", None)?,
            Stop::Breakpoint => {
                let note = self.cpu.take_breakpoint_error();
                c.stopped("breakpoint", note)?;
            }
            Stop::Watchpoint(_) => c.stopped("data breakpoint", None)?,
            Stop::Condition => c.stopped("breakpoint", None)?,
            Stop::Error => {
                let message = res.error.unwrap_or_else(|| "Runtime error".into());
                c.output("stderr", &format!("{message}\n"))?;
                c.stopped("exception", Some(message))?;
            }
            Stop::Halted => self.finish(c)?,
        }
        Ok(())
    }

    fn finish<W: Write>(&mut self, c: &mut Conn<W>) -> io::Result<()> {
        self.goal = None;
        if std::mem::replace(&mut self.ended, true) {
            return Ok(());
        }
        c.event("exited", json!({ "exitCode": self.cpu.exit_code }))?;
        c.event("terminated", json!({}))
    }

    fn handle<W: Write>(&mut self, c: &mut Conn<W>, req: &Value) -> io::Result<()> {
        let args = &req["arguments"];
        let cmd = text(req, "command");
        match cmd {
            "launch" | "attach" => {
                let res = if cmd == "launch" {
                    self.launched = true;
                    self.load(args)
                } else {
                    self.attach(args)
                };
                let ok = res.is_ok();
                c.reply(req, res.map(|()| json!({})))?;
                if ok {
                    self.reapply_breakpoints(c)?;
                    // Sent only now: lines can be checked once the program is assembled.
                    c.event("initialized", json!({}))?;
                }
                Ok(())
            }
            "configurationDone" => {
                c.reply(req, Ok(json!({})))?;
                if self.prog.is_some() && !std::mem::replace(&mut self.configured, true) {
                    self.start(c)?;
                }
                Ok(())
            }
            "restart" => {
                self.goal = None;
                let res = self.restart(args);
                let ok = res.is_ok();
                c.reply(req, res.map(|()| json!({})))?;
                if ok {
                    self.reapply_breakpoints(c)?;
                    self.start(c)?;
                }
                Ok(())
            }
            "terminate" => {
                c.reply(req, Ok(json!({})))?;
                self.finish(c)
            }
            "pause" => {
                c.reply(req, Ok(json!({})))?;
                if self.goal.take().is_some() {
                    c.stopped("pause", None)?;
                }
                Ok(())
            }
            "continue" | "next" | "stepIn" | "stepOut" | "stepBack" => {
                let blocked = if self.prog.is_none() {
                    Some("No program is loaded")
                } else if self.ended {
                    Some("The program has ended")
                } else if self.goal.is_some() {
                    Some("The program is running")
                } else {
                    None
                };
                if let Some(why) = blocked {
                    return c.reply(req, Err(why.into()));
                }
                if cmd == "stepBack" {
                    if !self.cpu.step_back() {
                        return c.reply(req, Err("Cannot step back: no history available".into()));
                    }
                    self.out_len = self.cpu.screen.stdout_log.len();
                    c.reply(req, Ok(json!({})))?;
                    return c.stopped("step", None);
                }
                let goal = match cmd {
                    "continue" => Goal::Continue,
                    "next" => self.cpu.over_goal(),
                    "stepIn" => Goal::Step,
                    _ => self.cpu.out_goal(),
                };
                c.reply(req, Ok(json!({ "allThreadsContinued": true })))?;
                self.goal = Some(goal);
                Ok(())
            }
            _ => {
                let res = self.query(cmd, args);
                c.reply(req, res)
            }
        }
    }

    /// Requests that answer from the current state and send no events.
    fn query(&mut self, cmd: &str, args: &Value) -> Result<Value, String> {
        Ok(match cmd {
            "initialize" => json!({
                "supportsConfigurationDoneRequest": true,
                "supportsConditionalBreakpoints": true,
                "supportsHitConditionalBreakpoints": true,
                "supportsLogPoints": true,
                "supportsStepBack": true,
                "supportsRestartRequest": true,
                "supportsTerminateRequest": true,
                "supportTerminateDebuggee": true,
                "supportsLoadedSourcesRequest": true,
                "supportsReadMemoryRequest": true,
                "supportsWriteMemoryRequest": true,
                "supportsDisassembleRequest": true,
                "supportsSetVariable": true,
                "supportsEvaluateForHovers": true
            }),
            "setBreakpoints" => self.set_breakpoints(args),
            "setExceptionBreakpoints" => json!({}),
            "threads" => json!({ "threads": [{ "id": 1, "name": "8086 Main" }] }),
            "loadedSources" => json!({ "sources": self.source().into_iter().collect::<Vec<_>>() }),
            "stackTrace" => self.stack_trace(args),
            "scopes" => {
                let scope = |(name, id): (&str, i64)| json!({ "name": name, "variablesReference": id, "expensive": false });
                let all = [("Registers", REGISTERS), ("Segments", SEGMENTS), ("Flags", FLAGS), ("Stack", STACK), ("Variables", VARIABLES)];
                json!({ "scopes": all.map(scope) })
            }
            "variables" => json!({ "variables": self.variables(args["variablesReference"].as_i64().unwrap_or(0)) }),
            "setVariable" => {
                let name = text(args, "name");
                let target = match args["variablesReference"].as_i64() {
                    // Shown as `SS:FFFE`.
                    Some(STACK) => format!("word ptr [SS:0{}h]", name.trim_start_matches("SS:")),
                    _ => name.to_string(),
                };
                json!({ "value": self.assign(&target, text(args, "value"))? })
            }
            "evaluate" => {
                let expr = text(args, "expression");
                if let Some(keys) = expr.trim_start().strip_prefix("input ").filter(|_| args["context"] == "repl") {
                    self.input.extend(keys.replace("\\n", "\n").bytes());
                    self.feed_keys();
                    return Ok(json!({ "result": "ok", "variablesReference": 0 }));
                }
                let mut body = json!({ "result": self.cpu.describe(expr)?, "variablesReference": 0 });
                if let Some(Place::Mem { seg, off }) = self.cpu.eval(expr)?.place {
                    body["memoryReference"] = format!("0x{:05X}", phys_addr(seg, off)).into();
                }
                body
            }
            "readMemory" => {
                let base = self.memory_base(args)?;
                let count = (args["count"].as_u64().unwrap_or(16) as usize).min(4096);
                let bytes: Vec<u8> = (0..count).map(|i| self.cpu.read_phys8(base + i)).collect();
                json!({ "address": format!("0x{base:05X}"), "data": base64_encode(&bytes) })
            }
            "writeMemory" => {
                let base = self.memory_base(args)?;
                let bytes = base64_decode(text(args, "data"));
                for (i, b) in bytes.iter().enumerate() {
                    self.cpu.write_phys8(base + i, *b);
                }
                json!({ "bytesWritten": bytes.len() })
            }
            "disassemble" => self.disassemble(args)?,
            _ => return Err(format!("Unsupported request '{cmd}'")),
        })
    }

    fn assign(&mut self, target: &str, value: &str) -> Result<String, String> {
        let value = match value.trim() {
            "true" => "1",
            "false" => "0",
            v => v,
        };
        let res = self.cpu.assign(target, value).or_else(|e| {
            // The client offers the shown text for editing: `1234h (4660)`.
            let (head, _) = value.split_once(" (").ok_or(e)?;
            self.cpu.assign(target, head)
        });
        res.map(|v| v.to_string())
    }

    fn source(&self) -> Option<Value> {
        let path = self.prog.as_ref()?.path.as_ref()?;
        let name = path.file_name().unwrap_or(path.as_os_str()).to_string_lossy();
        Some(json!({ "name": name, "path": path }))
    }

    fn stack_trace(&self, args: &Value) -> Value {
        let regs = &self.cpu.regs;
        let mut places = vec![(regs.cs, regs.ip, false, false)];
        places.extend(self.cpu.call_frames().iter().map(|f| (f.cs, f.ip, true, f.interrupt)));
        let frames: Vec<Value> = places
            .iter()
            .enumerate()
            .map(|(i, &(cs, ip, caller, _))| {
                let addr = phys_addr(cs, ip) as u32;
                // A caller is shown at its CALL, which ends where the return address starts.
                let line = self.prog.as_ref().and_then(|p| {
                    if caller {
                        let calls = p.asm.listing.iter().filter(|e| !e.bytes.is_empty() && e.phys_addr < addr);
                        calls.max_by_key(|e| e.phys_addr).filter(|e| addr - e.phys_addr <= e.bytes.len() as u32).map(|e| e.line)
                    } else {
                        p.asm.addr_to_line.get(&addr).copied()
                    }
                });
                let name = self.procedure(addr).map_or(String::new(), |n| format!("{n} "));
                // Which frame is an interrupt handler is known by the caller it interrupted.
                let kind = if places.get(i + 1).is_some_and(|p| p.3) { " [interrupt]" } else { "" };
                let mut frame = json!({
                    "id": i + 1,
                    "name": format!("{name}{cs:04X}:{ip:04X}{kind}"),
                    "line": line.unwrap_or(0),
                    "column": line.map_or(0, |_| 1),
                    "instructionPointerReference": format!("0x{addr:05X}")
                });
                if let Some(source) = line.and_then(|_| self.source()) {
                    frame["source"] = source;
                }
                frame
            })
            .collect();
        let from = (args["startFrame"].as_u64().unwrap_or(0) as usize).min(frames.len());
        let count = match args["levels"].as_u64() {
            None | Some(0) => usize::MAX,
            Some(n) => n as usize,
        };
        json!({ "totalFrames": frames.len(), "stackFrames": frames.iter().skip(from).take(count).collect::<Vec<_>>() })
    }

    /// Name of the procedure, or of the closest label, that `addr` is in.
    fn procedure(&self, addr: u32) -> Option<&str> {
        let inside = self.prog.as_ref().is_some_and(|p| p.asm.listing.iter().any(|e| e.phys_addr == addr));
        let before = |kind: &str| {
            let symbols = self.cpu.symbols().iter().filter(|s| s.kind == kind && s.phys_addr <= addr);
            symbols.max_by_key(|s| s.phys_addr).map(|s| s.name.as_str())
        };
        inside.then(|| before("proc").or_else(|| before("label"))).flatten()
    }

    fn variables(&self, scope: i64) -> Vec<Value> {
        let cpu = &self.cpu;
        let names = |names: &[&str]| {
            let var = |n: &&str| json!({ "name": n, "value": cpu.describe(n).unwrap_or_default(), "evaluateName": n, "variablesReference": 0 });
            names.iter().map(var).collect()
        };
        match scope {
            REGISTERS => names(&["AX", "BX", "CX", "DX", "SP", "BP", "SI", "DI", "IP", "FLAGS"]),
            SEGMENTS => names(&["CS", "DS", "ES", "SS"]),
            FLAGS => names(&["CF", "PF", "AF", "ZF", "SF", "TF", "IF", "DF", "OF"]),
            STACK => (cpu.regs.sp..=0xFFFE)
                .step_by(2)
                .take(STACK_WORDS)
                .map(|off| {
                    let expr = format!("word ptr [SS:0{off:04X}h]");
                    let note = cpu.stack_annotations.get(&off).map_or(String::new(), |a| format!("  {}", a.label));
                    json!({
                        "name": format!("SS:{off:04X}"),
                        "value": format!("{}{note}", cpu.describe(&expr).unwrap_or_default()),
                        "evaluateName": expr,
                        "memoryReference": format!("0x{:05X}", phys_addr(cpu.regs.ss, off)),
                        "variablesReference": 0
                    })
                })
                .collect(),
            VARIABLES => cpu
                .symbols()
                .iter()
                .filter(|s| s.kind == "var")
                .map(|s| {
                    json!({
                        "name": s.name,
                        "value": cpu.describe(&s.name).unwrap_or_default(),
                        "evaluateName": s.name,
                        "memoryReference": format!("0x{:05X}", s.phys_addr),
                        "variablesReference": 0
                    })
                })
                .collect(),
            _ => Vec::new(),
        }
    }

    fn memory_base(&self, args: &Value) -> Result<usize, String> {
        let raw = args["memoryReference"].as_str().ok_or("Missing memoryReference")?;
        let base = parse_mem_ref(raw).ok_or("Invalid memoryReference")? as i64;
        Ok(base.wrapping_add(args["offset"].as_i64().unwrap_or(0)).rem_euclid(1 << 20) as usize)
    }

    fn disassemble(&self, args: &Value) -> Result<Value, String> {
        let addr = self.memory_base(args)?;
        let count = (args["instructionCount"].as_u64().unwrap_or(16) as usize).min(64);
        // Keep the segment the program uses, so that targets read like the listing.
        let cs = self.cpu.regs.cs;
        let (seg, off) = match addr.checked_sub((cs as usize) << 4) {
            Some(off) if off <= 0xFFFF => (cs, off as u16),
            _ if addr >= 0xFFFF0 => (0xFFFF, (addr - 0xFFFF0) as u16),
            _ => ((addr >> 4) as u16, (addr & 0x0F) as u16),
        };
        let instructions: Vec<Value> = disassemble_range(&self.cpu.ram, seg, off, count)
            .into_iter()
            .map(|ins| {
                let bytes: Vec<String> = ins.bytes.iter().map(|b| format!("{b:02X}")).collect();
                json!({
                    "address": format!("0x{:05X}", ins.phys_addr),
                    "instructionBytes": bytes.join(" "),
                    "instruction": ins.text
                })
            })
            .collect();
        Ok(json!({ "instructions": instructions }))
    }
}

/// Reads one message; `None` at the end of the input or when it is not DAP. Unknown header lines
/// are refused: a web page can make a browser send an HTTP request with a DAP body to the port.
fn read_dap_message<R: BufRead>(reader: &mut R) -> Option<Value> {
    let mut len = 0usize;
    loop {
        let mut line = Vec::new();
        if io::Read::take(&mut *reader, 1024).read_until(b'\n', &mut line).ok()? == 0 {
            return None;
        }
        let line = std::str::from_utf8(&line).ok()?.trim();
        if line.is_empty() {
            break;
        }
        match line.split_once(':')? {
            (name, n) if name.eq_ignore_ascii_case("Content-Length") => len = n.trim().parse().ok()?,
            (name, _) if name.eq_ignore_ascii_case("Content-Type") => {}
            _ => return None,
        }
    }
    if len == 0 || len > MAX_MESSAGE {
        return None;
    }
    let mut buf = vec![0u8; len];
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

//! Talks to the real `retroproc-dap` process, over its pipes and over TCP.

use std::io::{BufRead, BufReader, Read, Write};
use std::net::{Shutdown, TcpStream, UdpSocket};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{channel, Receiver};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const WAIT: Duration = Duration::from_secs(20);

const LOOP: &str = "org 100h\nstart:\ninc ax\njmp start\n";

const CALLS: &str = "org 100h
    mov cx, 3
    call outer
    mov dx, 7
    hlt
outer proc
    call inner
    inc bx
    ret
outer endp
inner proc
    inc si
    inc si
    ret
inner endp
";

/// Kills the process when a test fails before it ended by itself.
struct Server(Child);

impl Server {
    fn start(args: &[&str]) -> Self {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_retroproc-dap"));
        cmd.args(args).stdin(Stdio::piped()).stdout(Stdio::piped());
        Server(cmd.spawn().unwrap())
    }

    fn assert_exits(&mut self) {
        let end = Instant::now() + WAIT;
        while Instant::now() < end {
            if let Some(status) = self.0.try_wait().unwrap() {
                assert!(status.success(), "{status}");
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        panic!("the server is still running");
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

struct Client {
    w: Box<dyn Write>,
    rx: Receiver<Value>,
    seq: i64,
    /// Events that came while something else was waited for.
    events: Vec<Value>,
}

impl Client {
    fn new(w: impl Write + 'static, r: impl Read + Send + 'static) -> Self {
        let (tx, rx) = channel();
        std::thread::spawn(move || {
            let mut r = BufReader::new(r);
            loop {
                let mut head = String::new();
                while !head.ends_with("\r\n\r\n") {
                    if !matches!(r.read_line(&mut head), Ok(n) if n > 0) {
                        return;
                    }
                }
                let len: usize = head.trim().strip_prefix("Content-Length: ").unwrap().parse().unwrap();
                let mut body = vec![0; len];
                r.read_exact(&mut body).unwrap();
                if tx.send(serde_json::from_slice(&body).unwrap()).is_err() {
                    return;
                }
            }
        });
        Client { w: Box::new(w), rx, seq: 0, events: Vec::new() }
    }

    fn stdio(server: &mut Server) -> Self {
        Client::new(server.0.stdin.take().unwrap(), server.0.stdout.take().unwrap())
    }

    fn tcp(addr: &str) -> Self {
        let s = TcpStream::connect(addr).unwrap();
        Client::new(s.try_clone().unwrap(), s)
    }

    fn send(&mut self, command: &str, arguments: Value) {
        self.seq += 1;
        let body = json!({ "seq": self.seq, "type": "request", "command": command, "arguments": arguments }).to_string();
        write!(self.w, "Content-Length: {}\r\n\r\n{body}", body.len()).unwrap();
        self.w.flush().unwrap();
    }

    fn request(&mut self, command: &str, arguments: Value) -> Value {
        self.send(command, arguments);
        loop {
            let m = self.rx.recv_timeout(WAIT).unwrap_or_else(|e| panic!("no answer to {command}: {e}"));
            if m["type"] == "response" {
                assert_eq!((&m["request_seq"], &m["command"]), (&self.seq.into(), &command.into()));
                return m;
            }
            self.events.push(m);
        }
    }

    fn ok(&mut self, command: &str, arguments: Value) -> Value {
        let m = self.request(command, arguments);
        assert_eq!(m["success"], true, "{m}");
        m["body"].clone()
    }

    fn fails(&mut self, command: &str, arguments: Value) -> String {
        let m = self.request(command, arguments);
        assert_eq!(m["success"], false, "{m}");
        m["message"].as_str().unwrap().to_string()
    }

    /// The next event of this kind; the ones before it are dropped.
    fn event(&mut self, event: &str) -> Value {
        loop {
            let m = match self.events.is_empty() {
                false => self.events.remove(0),
                true => self.rx.recv_timeout(WAIT).unwrap_or_else(|e| panic!("no {event} event: {e}")),
            };
            if m["event"] == event {
                return m["body"].clone();
            }
        }
    }

    fn stopped(&mut self, reason: &str) -> Value {
        let body = self.event("stopped");
        assert_eq!(body["reason"], reason, "{body}");
        body
    }

    fn launch(&mut self, mut args: Value, breakpoints: Value) -> Value {
        self.ok("initialize", json!({ "adapterID": "retroproc" }));
        let source = json!({ "path": args["program"] });
        args["cwd"] = args["cwd"].as_str().unwrap_or("").into();
        self.ok("launch", args);
        self.event("initialized");
        let bps = self.ok("setBreakpoints", json!({ "source": source, "breakpoints": breakpoints }));
        self.ok("configurationDone", json!({}));
        bps["breakpoints"].clone()
    }

    fn line(&mut self) -> i64 {
        self.frames()[0].1
    }

    /// Name without the address, and line, of every frame.
    fn frames(&mut self) -> Vec<(String, i64)> {
        let body = self.ok("stackTrace", json!({ "threadId": 1 }));
        let frames = body["stackFrames"].as_array().unwrap();
        frames.iter().map(|f| (f["name"].as_str().unwrap().to_string(), f["line"].as_i64().unwrap())).collect()
    }

    fn eval(&mut self, expression: &str) -> String {
        let body = self.ok("evaluate", json!({ "expression": expression, "context": "watch" }));
        body["result"].as_str().unwrap().to_string()
    }
}

fn source(name: &str, text: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!("emu8086_dap_{}_{name}.asm", std::process::id()));
    std::fs::write(&path, text).unwrap();
    path
}

fn listen(file: Option<&PathBuf>) -> (Server, String) {
    let file = file.map(|f| f.to_str().unwrap().to_string());
    let mut args = vec!["--port", "0"];
    args.extend(file.as_deref());
    let mut server = Server::start(&args);
    let mut line = String::new();
    BufReader::new(server.0.stdout.take().unwrap()).read_line(&mut line).unwrap();
    let addr = line.trim().strip_prefix("DAP server listening at: ").expect("address line").to_string();
    (server, addr)
}

#[test]
fn pause_cuts_an_infinite_loop_over_stdio() {
    let path = source("loop", LOOP);
    let mut server = Server::start(&[]);
    let mut c = Client::stdio(&mut server);
    c.launch(json!({ "program": path, "stopOnEntry": false }), json!([]));
    // Requests are answered while the program runs.
    let before = c.eval("AX");
    assert!(c.fails("next", json!({ "threadId": 1 })).contains("running"));
    while c.eval("AX") == before {}
    c.ok("pause", json!({ "threadId": 1 }));
    c.stopped("pause");
    let at = c.eval("AX");
    std::thread::sleep(Duration::from_millis(50));
    assert_eq!(c.eval("AX"), at, "the program still runs after pause");
    assert!((3..=4).contains(&c.line()));

    // A breakpoint set while it runs is hit too.
    c.ok("continue", json!({ "threadId": 1 }));
    c.ok("setBreakpoints", json!({ "source": { "path": path }, "breakpoints": [{ "line": 4 }] }));
    c.stopped("breakpoint");
    assert_eq!(c.line(), 4);

    c.ok("terminate", json!({}));
    c.event("terminated");
    c.ok("disconnect", json!({}));
    server.assert_exits();
    let _ = std::fs::remove_file(path);
}

#[test]
fn closing_the_pipe_ends_a_running_server() {
    let path = source("eof", LOOP);
    let mut server = Server::start(&[]);
    let mut c = Client::stdio(&mut server);
    c.launch(json!({ "program": path, "stopOnEntry": false }), json!([]));
    c.eval("AX");
    drop(c);
    server.assert_exits();
    let _ = std::fs::remove_file(path);
}

#[test]
fn step_back_memory_and_disassembly() {
    let path = source("mem", "org 100h\nmov ax, 1234h\nmov bx, 5\nhlt\n");
    let mut server = Server::start(&[]);
    let mut c = Client::stdio(&mut server);
    c.launch(json!({ "program": path }), json!([{ "line": 3 }]));
    c.stopped("entry");
    c.ok("next", json!({ "threadId": 1 }));
    c.event("stopped");
    let regs = c.ok("variables", json!({ "variablesReference": 1 }));
    assert_eq!(regs["variables"][0]["value"], "1234h (4660)");
    c.ok("stepBack", json!({ "threadId": 1 }));
    c.stopped("step");
    assert_eq!(c.eval("AX"), "0000h (0)");
    let mem = c.ok("readMemory", json!({ "memoryReference": "0700:0100", "count": 4 }));
    assert_eq!(mem["data"], "uDQSuw==");
    c.ok("writeMemory", json!({ "memoryReference": "0x07101", "data": "eFY=" }));
    c.ok("stepIn", json!({ "threadId": 1 }));
    c.event("stopped");
    assert_eq!(c.eval("AX"), "5678h (22136)");
    let dis = c.ok("disassemble", json!({ "memoryReference": "0700:0100", "instructionCount": 2 }));
    assert_eq!(dis["instructions"].as_array().unwrap().len(), 2);
    let _ = std::fs::remove_file(path);
}

#[test]
fn conditional_hit_and_log_breakpoints() {
    let path = source("cond", "org 100h\nmov cx, 10\nagain:\ninc ax\n\ninc bx\nloop again\nhlt\n");
    let mut server = Server::start(&[]);
    let mut c = Client::stdio(&mut server);
    let bps = c.launch(
        json!({ "program": path, "stopOnEntry": false }),
        json!([
            { "line": 5, "condition": "AX == 4 && cx > 2" },
            { "line": 7, "logMessage": "ax={AX}" },
            { "line": 8 },
            { "line": 4, "condition": "AX ==" },
            { "line": 4, "hitCondition": "often" }
        ]),
    );
    // Line 5 is empty; the breakpoint moves to the instruction after it.
    assert_eq!((&bps[0]["verified"], &bps[0]["line"]), (&true.into(), &6.into()));
    assert_eq!(bps[3]["verified"], false);
    assert!(bps[4]["message"].as_str().unwrap().contains("often"), "{bps}");
    c.stopped("breakpoint");
    assert_eq!((c.line(), c.eval("AX")), (6, "0004h (4)".into()));

    c.ok("setBreakpoints", json!({ "source": { "path": path }, "breakpoints": [{ "line": 6, "hitCondition": "3" }, { "line": 7, "logMessage": "ax={AX}" }] }));
    c.ok("continue", json!({ "threadId": 1 }));
    let mut log = Vec::new();
    while log.len() < 2 {
        log.push(c.event("output")["output"].as_str().unwrap().to_string());
    }
    assert_eq!(log, ["ax=0004h (4)\n", "ax=0005h (5)\n"]);
    c.stopped("breakpoint");
    assert_eq!(c.eval("AX"), "0007h (7)");

    let other = c.ok("setBreakpoints", json!({ "source": { "path": "/other.asm" }, "breakpoints": [{ "line": 1 }] }));
    assert_eq!(other["breakpoints"][0]["verified"], false);
    let _ = std::fs::remove_file(path);
}

#[test]
fn step_out_of_nested_calls_and_stack_trace() {
    let path = source("calls", CALLS);
    let mut server = Server::start(&[]);
    let mut c = Client::stdio(&mut server);
    c.launch(json!({ "program": path, "stopOnEntry": false }), json!([{ "line": 12 }]));
    c.stopped("breakpoint");
    let frames = c.frames();
    let lines: Vec<i64> = frames.iter().map(|f| f.1).collect();
    assert_eq!(lines, [12, 7, 3], "{frames:?}");
    assert!(frames[0].0.to_lowercase().starts_with("inner") && frames[1].0.to_lowercase().starts_with("outer"), "{frames:?}");
    c.ok("stepOut", json!({ "threadId": 1 }));
    c.stopped("step");
    assert_eq!((c.line(), c.eval("SI")), (8, "0002h (2)".into()));
    c.ok("stepOut", json!({ "threadId": 1 }));
    c.stopped("step");
    assert_eq!((c.line(), c.eval("BX")), (4, "0001h (1)".into()));
    let _ = std::fs::remove_file(path);
}

#[test]
fn values_stack_sources_and_editing() {
    let path = source(
        "values",
        "org 100h\njmp start\nmsg db 'hi', 0\nnum dw 300\nstart:\nmov si, offset msg\npush 1234h\nmov cx, 1\nhlt\n",
    );
    let mut server = Server::start(&[]);
    let mut c = Client::stdio(&mut server);
    c.launch(json!({ "program": path, "stopOnEntry": false }), json!([{ "line": 8 }]));
    c.stopped("breakpoint");
    assert_eq!(c.eval("[DS:SI]"), "68h (104) 'h'");
    assert_eq!(c.eval("byte ptr [si+1]"), "69h (105) 'i'");
    assert_eq!(c.eval("num"), "012Ch (300)");
    assert!(c.fails("evaluate", json!({ "expression": "1/0" })).contains("Division by zero"));

    let scopes = c.ok("scopes", json!({ "frameId": 1 }));
    let stack = scopes["scopes"].as_array().unwrap().iter().find(|s| s["name"] == "Stack").unwrap()["variablesReference"].clone();
    let top = c.ok("variables", json!({ "variablesReference": stack }))["variables"][0].clone();
    assert_eq!(top["name"], "SS:FFFC");
    assert!(top["value"].as_str().unwrap().starts_with("1234h (4660)"), "{top}");
    let set = c.ok("setVariable", json!({ "variablesReference": stack, "name": "SS:FFFC", "value": "0ABCDh" }));
    assert!(set["value"].as_str().unwrap().starts_with("ABCDh"), "{set}");
    assert!(c.eval("word ptr [SS:SP]").starts_with("ABCDh"));
    c.ok("setVariable", json!({ "variablesReference": 5, "name": "num", "value": "7" }));
    assert_eq!(c.eval("num"), "0007h (7)");

    let sources = c.ok("loadedSources", json!({}));
    assert_eq!(sources["sources"][0]["path"], path.to_str().unwrap());
    assert!(c.fails("reverseContinue", json!({})).contains("Unsupported"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn restart_rereads_the_source_and_keeps_breakpoints() {
    let path = source("restart", "org 100h\nmov ax, 1\nmov bx, ax\nhlt\n");
    let mut server = Server::start(&[]);
    let mut c = Client::stdio(&mut server);
    c.launch(json!({ "program": path, "stopOnEntry": false }), json!([{ "line": 3 }]));
    c.stopped("breakpoint");
    std::fs::write(&path, "org 100h\nmov ax, 2\nmov bx, ax\nhlt\n").unwrap();
    c.ok("restart", json!({}));
    c.stopped("breakpoint");
    assert_eq!((c.line(), c.eval("AX")), (3, "0002h (2)".into()));

    // A broken source is reported and the old program stays.
    std::fs::write(&path, "org 100h\nmov ax,\n").unwrap();
    assert!(c.fails("restart", json!({})).starts_with("Line 2"));
    assert_eq!(c.eval("AX"), "0002h (2)");

    c.ok("continue", json!({ "threadId": 1 }));
    c.event("exited");
    c.event("terminated");
    assert!(c.fails("continue", json!({})).contains("ended"));
    let _ = std::fs::remove_file(path);
}

#[test]
fn program_input_and_output() {
    let path = source("io", "org 100h\nmov ah, 1\nint 21h\nmov ah, 1\nint 21h\nmov dl, '!'\nmov ah, 2\nint 21h\nmov ah, 4Ch\nmov al, 3\nint 21h\n");
    let mut server = Server::start(&[]);
    let mut c = Client::stdio(&mut server);
    c.launch(json!({ "program": path, "stopOnEntry": false, "input": "a" }), json!([]));
    let stop = c.stopped("pause");
    assert!(stop["text"].as_str().unwrap().contains("key"), "{stop}");
    c.ok("evaluate", json!({ "expression": "input b", "context": "repl" }));
    c.ok("continue", json!({ "threadId": 1 }));
    let mut out = String::new();
    while !out.contains('!') {
        out += c.event("output")["output"].as_str().unwrap();
    }
    assert!(out.contains("b!"), "{out}");
    assert_eq!(c.event("exited")["exitCode"], 3);
    let _ = std::fs::remove_file(path);
}

#[test]
fn tcp_is_local_only_and_attach_keeps_the_program() {
    let path = source("tcp", LOOP);
    let (mut server, addr) = listen(Some(&path));
    assert!(addr.starts_with("127.0.0.1:"), "{addr}");
    // The address this computer has on its network; nothing is sent to find it.
    let lan = UdpSocket::bind("0.0.0.0:0").and_then(|s| s.connect("192.0.2.1:9").and_then(|()| s.local_addr()));
    if let Some(ip) = lan.ok().map(|a| a.ip()).filter(|ip| !ip.is_loopback()) {
        let port: u16 = addr.rsplit(':').next().unwrap().parse().unwrap();
        assert!(TcpStream::connect_timeout(&(ip, port).into(), Duration::from_secs(2)).is_err(), "reachable at {ip}");
    }

    let attach = |c: &mut Client| {
        c.ok("initialize", json!({}));
        c.ok("attach", json!({}));
        c.event("initialized");
        c.ok("configurationDone", json!({}));
        c.stopped("entry");
    };
    let mut c = Client::tcp(&addr);
    attach(&mut c);
    c.ok("continue", json!({ "threadId": 1 }));
    while c.eval("AX") == "0000h (0)" {}
    c.ok("pause", json!({ "threadId": 1 }));
    c.stopped("pause");
    let ax = c.eval("AX");
    c.ok("disconnect", json!({}));

    // The program is as the first client left it.
    let mut c = Client::tcp(&addr);
    attach(&mut c);
    assert_eq!(c.eval("AX"), ax);
    c.ok("disconnect", json!({ "terminateDebuggee": true }));
    server.assert_exits();
    let _ = std::fs::remove_file(path);
}

#[test]
fn tcp_launch_pause_and_end() {
    let path = source("tcp_launch", LOOP);
    let (mut server, addr) = listen(None);
    let mut c = Client::tcp(&addr);
    assert!(c.fails("attach", json!({})).contains("No program"));
    c.launch(json!({ "program": path, "stopOnEntry": false }), json!([]));
    c.ok("pause", json!({ "threadId": 1 }));
    c.stopped("pause");
    c.ok("disconnect", json!({}));
    server.assert_exits();
    let _ = std::fs::remove_file(path);
}

#[test]
fn an_http_request_cannot_start_a_program() {
    let path = source("http", LOOP);
    let (_server, addr) = listen(None);
    let body = json!({ "seq": 1, "type": "request", "command": "launch", "arguments": { "program": path } }).to_string();
    let mut s = TcpStream::connect(&addr).unwrap();
    let _ = write!(s, "POST / HTTP/1.1\r\nHost: x\r\nContent-Length: {}\r\n\r\n{body}", body.len());
    let _ = s.shutdown(Shutdown::Write);
    let mut answer = String::new();
    let _ = s.read_to_string(&mut answer);
    assert_eq!(answer, "");
    // Refused, and the server still waits for a real client.
    assert!(Client::tcp(&addr).fails("attach", json!({})).contains("No program"));
    let _ = std::fs::remove_file(path);
}

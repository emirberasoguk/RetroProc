use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LspCompletionItem {
    pub label: String,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LspSymbolInfo {
    pub name: String,
    pub line: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LspLocation {
    pub uri: String,
    pub line: u32,
    pub character: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LspTextEdit {
    pub start_line: u32,
    pub start_char: u32,
    pub end_line: u32,
    pub end_char: u32,
    pub new_text: String,
}

/// A command that does not open a console window when the GUI starts it on Windows.
pub fn background_command(program: impl AsRef<std::ffi::OsStr>) -> Command {
    #[allow(unused_mut)]
    let mut cmd = Command::new(program);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// A diagnostic as the server published it. Lines are 1-based.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LspDiagnostic {
    pub line: u32,
    pub warning: bool,
    pub message: String,
}

/// A request that was sent without waiting for the answer.
#[derive(Debug)]
pub struct LspCall {
    id: i64,
    rx: Receiver<Value>,
}

impl LspCall {
    /// `None` while the answer is still on its way.
    pub fn poll(&self) -> Option<Result<Value, String>> {
        match self.rx.try_recv() {
            Ok(resp) => Some(answer(resp)),
            Err(mpsc::TryRecvError::Empty) => None,
            Err(mpsc::TryRecvError::Disconnected) => Some(Err("LSP server closed".into())),
        }
    }
}

fn answer(mut resp: Value) -> Result<Value, String> {
    match resp.get("error") {
        Some(err) => Err(format!("LSP error: {}", err)),
        None => Ok(resp["result"].take()),
    }
}

type Pending = Arc<Mutex<HashMap<i64, mpsc::Sender<Value>>>>;
type Diagnostics = Arc<Mutex<HashMap<String, (i32, Vec<LspDiagnostic>)>>>;

pub struct LspClient {
    child: Child,
    /// Messages go through a thread, so a server that stopped reading cannot block the caller.
    out: mpsc::Sender<Vec<u8>>,
    next_id: i64,
    pending: Pending,
    diagnostics: Diagnostics,
    alive: Arc<AtomicBool>,
    waker: Arc<Mutex<Option<fn()>>>,
    /// Version and text of each open document, as the server has them.
    docs: HashMap<String, (i32, String)>,
    semantic_legend: Vec<String>,
}

impl LspClient {
    pub fn find_binary() -> Option<PathBuf> {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let candidate = dir.join(if cfg!(windows) {
                    "retroproc-lsp.exe"
                } else {
                    "retroproc-lsp"
                });
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        Some(PathBuf::from("retroproc-lsp"))
    }

    pub fn spawn_auto() -> Result<Self, String> {
        Self::spawn_auto_with_locale(None)
    }

    /// Like `spawn_auto`, passing `--locale <en|tr>` to the server when given.
    pub fn spawn_auto_with_locale(locale: Option<&str>) -> Result<Self, String> {
        let bin = Self::find_binary().ok_or_else(|| "retroproc-lsp not found".to_string())?;
        Self::spawn_with_args(&bin, locale)
    }

    pub fn spawn(bin_path: &Path) -> Result<Self, String> {
        Self::spawn_with_args(bin_path, None)
    }

    fn spawn_with_args(bin_path: &Path, locale: Option<&str>) -> Result<Self, String> {
        let mut cmd = background_command(bin_path);
        if let Some(l) = locale {
            cmd.arg("--locale").arg(l);
        }
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("Failed to spawn {}: {}", bin_path.display(), e))?;

        let mut stdin = child.stdin.take().ok_or("Missing stdin")?;
        let stdout = child.stdout.take().ok_or("Missing stdout")?;

        let pending = Pending::default();
        let diagnostics = Diagnostics::default();
        let alive = Arc::new(AtomicBool::new(true));
        let waker: Arc<Mutex<Option<fn()>>> = Arc::default();

        let (out, out_rx) = mpsc::channel::<Vec<u8>>();
        thread::spawn(move || {
            for bytes in out_rx {
                if stdin.write_all(&bytes).and_then(|_| stdin.flush()).is_err() {
                    break;
                }
            }
        });

        let (pending_bg, diags_bg, alive_bg, waker_bg) =
            (pending.clone(), diagnostics.clone(), alive.clone(), waker.clone());
        thread::spawn(move || {
            let wake = || {
                let f = waker_bg.lock().ok().and_then(|w| *w);
                if let Some(f) = f {
                    f();
                }
            };
            let mut reader = BufReader::new(stdout);
            while let Some(msg) = read_lsp_message(&mut reader) {
                if let Some(id) = msg.get("id").and_then(|v| v.as_i64()) {
                    let tx = pending_bg.lock().ok().and_then(|mut m| m.remove(&id));
                    if let Some(tx) = tx {
                        let _ = tx.send(msg);
                    }
                } else if msg["method"] == "textDocument/publishDiagnostics" {
                    let params = &msg["params"];
                    let uri = params["uri"].as_str().unwrap_or("").to_string();
                    let version = params["version"].as_i64().unwrap_or(0) as i32;
                    let list = params["diagnostics"].as_array().map(|a| a.iter().map(parse_diagnostic).collect());
                    if let Ok(mut map) = diags_bg.lock() {
                        map.insert(uri, (version, list.unwrap_or_default()));
                    }
                }
                wake();
            }
            alive_bg.store(false, Ordering::SeqCst);
            // Dropping the senders ends every request that is still waiting.
            if let Ok(mut map) = pending_bg.lock() {
                map.clear();
            }
            wake();
        });

        let mut client = Self {
            child,
            out,
            next_id: 1,
            pending,
            diagnostics,
            alive,
            waker,
            docs: HashMap::new(),
            semantic_legend: Vec::new(),
        };
        client.initialize()?;
        Ok(client)
    }

    /// False once the server process closed its output.
    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// Ends the server without asking it.
    pub fn kill_process(&mut self) {
        let _ = self.child.kill();
    }

    /// `f` runs on the reader thread after each message and when the server goes away.
    pub fn set_waker(&self, f: fn()) {
        if let Ok(mut w) = self.waker.lock() {
            *w = Some(f);
        }
    }

    /// Names of the token types in `textDocument/semanticTokens` answers.
    pub fn semantic_legend(&self) -> &[String] {
        &self.semantic_legend
    }

    fn send_raw(&mut self, msg: &Value) -> Result<(), String> {
        let body = serde_json::to_string(msg).map_err(|e| e.to_string())?;
        let bytes = format!("Content-Length: {}\r\n\r\n{}", body.len(), body).into_bytes();
        self.out.send(bytes).map_err(|_| "LSP server closed".to_string())
    }

    /// Sends a request and returns at once; ask the result with `LspCall::poll`.
    pub fn start(&mut self, method: &str, params: Value) -> Result<LspCall, String> {
        let id = self.next_id;
        self.next_id += 1;
        let (tx, rx) = mpsc::channel();
        if let Ok(mut map) = self.pending.lock() {
            map.insert(id, tx);
        }
        // Checked after the insert: the reader clears the map after it marks the server dead.
        let sent = if self.is_alive() {
            self.send_raw(&json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))
        } else {
            Err("LSP server closed".into())
        };
        if let Err(e) = sent {
            self.forget(id);
            return Err(e);
        }
        Ok(LspCall { id, rx })
    }

    fn forget(&self, id: i64) -> bool {
        self.pending.lock().is_ok_and(|mut m| m.remove(&id).is_some())
    }

    /// Tells the server that the answer is no longer needed.
    pub fn cancel(&mut self, call: LspCall) {
        if self.forget(call.id) {
            let _ = self.notify("$/cancelRequest", json!({ "id": call.id }));
        }
    }

    /// Sends a request and waits for the answer, up to 3 seconds. Not for work done while typing.
    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let call = self.start(method, params)?;
        match call.rx.recv_timeout(Duration::from_secs(3)) {
            Ok(v) => answer(v),
            Err(mpsc::RecvTimeoutError::Disconnected) => Err("LSP server closed".into()),
            Err(mpsc::RecvTimeoutError::Timeout) => {
                self.cancel(call);
                Err(format!("LSP timeout for {}", method))
            }
        }
    }

    fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        self.send_raw(&json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params
        }))
    }

    pub fn initialize(&mut self) -> Result<Value, String> {
        let res = self.request(
            "initialize",
            json!({
                "processId": std::process::id(),
                "rootUri": Value::Null,
                "capabilities": { "textDocument": { "completion": { "completionItem": { "snippetSupport": true } } } }
            }),
        )?;
        self.semantic_legend = res["capabilities"]["semanticTokensProvider"]["legend"]["tokenTypes"]
            .as_array()
            .map(|a| a.iter().filter_map(|v| v.as_str().map(String::from)).collect())
            .unwrap_or_default();
        self.notify("initialized", json!({}))?;
        Ok(res)
    }

    pub fn did_open(&mut self, uri: &str, text: &str) -> Result<(), String> {
        self.sync(uri, text).map(|_| ())
    }

    /// Brings the server's copy of `uri` up to `text`, sending only the part that changed.
    /// Returns the version of the document.
    pub fn sync(&mut self, uri: &str, text: &str) -> Result<i32, String> {
        let Some((version, old)) = self.docs.get(uri) else {
            let doc = json!({ "uri": uri, "languageId": "asm8086", "version": 1, "text": text });
            self.notify("textDocument/didOpen", json!({ "textDocument": doc }))?;
            self.docs.insert(uri.to_string(), (1, text.to_string()));
            return Ok(1);
        };
        if old == text {
            return Ok(*version);
        }
        let version = version + 1;
        let change = text_change(old, text);
        self.notify(
            "textDocument/didChange",
            json!({ "textDocument": { "uri": uri, "version": version }, "contentChanges": [change] }),
        )?;
        self.docs.insert(uri.to_string(), (version, text.to_string()));
        Ok(version)
    }

    /// Closes the documents for which `keep` is false.
    pub fn close_others(&mut self, keep: impl Fn(&str) -> bool) {
        let gone: Vec<String> = self.docs.keys().filter(|u| !keep(u)).cloned().collect();
        for uri in gone {
            let _ = self.notify("textDocument/didClose", json!({ "textDocument": { "uri": uri } }));
            self.docs.remove(&uri);
        }
    }

    /// The last diagnostics the server sent for `uri`, if they are about its current text.
    pub fn diagnostics(&self, uri: &str) -> Option<Vec<LspDiagnostic>> {
        let version = self.docs.get(uri)?.0;
        let map = self.diagnostics.lock().ok()?;
        map.get(uri).filter(|(v, _)| *v == version).map(|(_, d)| d.clone())
    }

    pub fn hover(&mut self, uri: &str, line: u32, character: u32) -> Result<Option<String>, String> {
        let res = self.request(
            "textDocument/hover",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character }
            }),
        )?;
        if res.is_null() {
            return Ok(None);
        }
        Ok(res["contents"]["value"]
            .as_str()
            .or_else(|| res["contents"].as_str())
            .map(String::from))
    }

    pub fn completion(
        &mut self,
        uri: &str,
        line: u32,
        character: u32,
    ) -> Result<Vec<LspCompletionItem>, String> {
        let res = self.request(
            "textDocument/completion",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character }
            }),
        )?;
        let arr = res["items"]
            .as_array()
            .or_else(|| res.as_array())
            .cloned()
            .unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|it| {
                Some(LspCompletionItem {
                    label: it["label"].as_str()?.to_string(),
                    detail: it["detail"].as_str().map(String::from),
                })
            })
            .collect())
    }

    pub fn goto_definition(
        &mut self,
        uri: &str,
        line: u32,
        character: u32,
    ) -> Result<Option<LspLocation>, String> {
        let res = self.request(
            "textDocument/definition",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character }
            }),
        )?;
        let obj = if res.is_array() {
            res.as_array().and_then(|a| a.first()).cloned()
        } else if res.is_object() {
            Some(res)
        } else {
            None
        };
        Ok(obj.and_then(|loc| {
            Some(LspLocation {
                uri: loc["uri"].as_str()?.to_string(),
                line: loc["range"]["start"]["line"].as_u64()? as u32,
                character: loc["range"]["start"]["character"].as_u64()? as u32,
            })
        }))
    }

    pub fn rename(
        &mut self,
        uri: &str,
        line: u32,
        character: u32,
        new_name: &str,
    ) -> Result<Vec<LspTextEdit>, String> {
        let res = self.request(
            "textDocument/rename",
            json!({
                "textDocument": { "uri": uri },
                "position": { "line": line, "character": character },
                "newName": new_name
            }),
        )?;
        let edits = res["changes"][uri]
            .as_array()
            .cloned()
            .unwrap_or_default();
        Ok(edits
            .into_iter()
            .filter_map(|e| {
                Some(LspTextEdit {
                    start_line: e["range"]["start"]["line"].as_u64()? as u32,
                    start_char: e["range"]["start"]["character"].as_u64()? as u32,
                    end_line: e["range"]["end"]["line"].as_u64()? as u32,
                    end_char: e["range"]["end"]["character"].as_u64()? as u32,
                    new_text: e["newText"].as_str()?.to_string(),
                })
            })
            .collect())
    }

    pub fn document_symbols(&mut self, uri: &str) -> Result<Vec<LspSymbolInfo>, String> {
        let res = self.request(
            "textDocument/documentSymbol",
            json!({ "textDocument": { "uri": uri } }),
        )?;
        let arr = res.as_array().cloned().unwrap_or_default();
        Ok(arr
            .into_iter()
            .filter_map(|s| {
                let line = s["location"]["range"]["start"]["line"]
                    .as_u64()
                    .or_else(|| s["range"]["start"]["line"].as_u64())? as u32;
                Some(LspSymbolInfo {
                    name: s["name"].as_str()?.to_string(),
                    line: line + 1,
                })
            })
            .collect())
    }

    pub fn shutdown(&mut self) {
        let _ = self.request("shutdown", Value::Null);
        let _ = self.notify("exit", Value::Null);
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for LspClient {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn parse_diagnostic(d: &Value) -> LspDiagnostic {
    LspDiagnostic {
        line: d["range"]["start"]["line"].as_u64().unwrap_or(0) as u32 + 1,
        warning: d["severity"].as_u64().unwrap_or(1) > 1,
        message: d["message"].as_str().unwrap_or("").to_string(),
    }
}

/// The `contentChanges` entry that turns `old` into `new`, with UTF-16 columns.
fn text_change(old: &str, new: &str) -> Value {
    let (a, b) = (old.as_bytes(), new.as_bytes());
    let mut start = a.iter().zip(b).take_while(|(x, y)| x == y).count();
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    let max = a.len().min(b.len()) - start;
    let mut tail = a.iter().rev().zip(b.iter().rev()).take(max).take_while(|(x, y)| x == y).count();
    while !old.is_char_boundary(a.len() - tail) || !new.is_char_boundary(b.len() - tail) {
        tail -= 1;
    }
    let end = a.len() - tail;
    // LSP has no position between CR and LF, so an edit that touches one sends the whole text.
    if [start, end].iter().any(|&i| i > 0 && a[i - 1] == b'\r') {
        return json!({ "text": new });
    }
    let pos = |at: usize| {
        let line_start = old[..at].rfind('\n').map_or(0, |i| i + 1);
        let line = a[..at].iter().filter(|&&c| c == b'\n').count();
        json!({ "line": line, "character": utf16_len(&old[line_start..at]) })
    };
    json!({ "range": { "start": pos(start), "end": pos(end) }, "text": &new[start..b.len() - tail] })
}

fn utf16_len(s: &str) -> u32 {
    s.chars().map(|c| c.len_utf16() as u32).sum()
}

/// Column in UTF-16 units of the character column `col` of `line`.
pub fn char_to_utf16(line: &str, col: usize) -> u32 {
    line.chars().take(col).map(|c| c.len_utf16() as u32).sum()
}

/// Character column of the UTF-16 column `col` of `line`.
pub fn utf16_to_char(line: &str, col: u32) -> usize {
    let mut units = 0;
    line.chars()
        .take_while(|c| {
            units += c.len_utf16() as u32;
            units <= col
        })
        .count()
}

/// `file://` address of a path, percent-encoded.
pub fn path_to_uri(path: &str) -> String {
    let path = path.replace('\\', "/");
    let mut out = String::from(if path.starts_with('/') { "file://" } else { "file:///" });
    for b in path.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~/:".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

pub fn uri_to_path(uri: &str) -> Option<String> {
    let raw = uri.strip_prefix("file://")?.as_bytes();
    let mut out = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        let hex = raw.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok());
        match hex.filter(|_| raw[i] == b'%').and_then(|h| u8::from_str_radix(h, 16).ok()) {
            Some(b) => {
                out.push(b);
                i += 3;
            }
            None => {
                out.push(raw[i]);
                i += 1;
            }
        }
    }
    let path = String::from_utf8(out).ok()?;
    // `/C:/dir` -> `C:/dir`
    let drive = path.as_bytes().get(2) == Some(&b':') && path.as_bytes()[1].is_ascii_alphabetic();
    Some(if drive { path[1..].to_string() } else { path })
}

fn read_lsp_message<R: BufRead + Read>(reader: &mut R) -> Option<Value> {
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

#[cfg(test)]
mod tests {
    use super::*;

    /// Applies a change the way the server does.
    fn apply(old: &str, change: &Value) -> String {
        let Some(range) = change.get("range") else {
            return change["text"].as_str().unwrap().into();
        };
        let at = |p: &Value| {
            let line = p["line"].as_u64().unwrap() as usize;
            let start: usize = old.split('\n').take(line).map(|l| l.len() + 1).sum();
            let text = old.split('\n').nth(line).unwrap();
            let col = utf16_to_char(text, p["character"].as_u64().unwrap() as u32);
            start + text.chars().take(col).map(char::len_utf8).sum::<usize>()
        };
        let mut out = old.to_string();
        out.replace_range(at(&range["start"])..at(&range["end"]), change["text"].as_str().unwrap());
        out
    }

    #[test]
    fn changes_are_small_and_use_utf16_columns() {
        let c = text_change("; \u{1F600} şığ\nmov ax, 1\n", "; \u{1F600} şığü\nmov ax, 1\n");
        assert_eq!(c["text"], "ü");
        assert_eq!(c["range"]["start"], json!({ "line": 0, "character": 8 }));
    }

    #[test]
    fn changes_rebuild_the_new_text() {
        let texts = [
            "",
            "a",
            "ğ",
            "ş",
            "\u{1F600}",
            "\u{1F601}",
            "; \u{1F600}ı\nmov ax, 1\n",
            "; \u{1F601}i\nmov ax, 1",
            "; \u{1F600}ı\r\nmov ax, 1\r\n",
            "; \u{1F600}ı\nmov ax, 1\r\n\r\n",
            "aaaa\naaaa\n",
            "aaaa\n",
            "\r",
            "x\r\ny",
            "x\ry",
            "x\ny",
        ];
        for old in texts {
            for new in texts {
                assert_eq!(apply(old, &text_change(old, new)), new, "{old:?} -> {new:?}");
            }
        }
    }

    #[test]
    fn columns_convert_both_ways() {
        let line = "ş\u{1F600}x";
        assert_eq!([0, 1, 2, 3].map(|c| char_to_utf16(line, c)), [0, 1, 3, 4]);
        assert_eq!([0, 1, 2, 3, 4, 9].map(|c| utf16_to_char(line, c)), [0, 1, 1, 2, 3, 3]);
    }

    #[test]
    fn paths_survive_the_uri() {
        for p in ["/home/a b/ödev #1.asm", "C:/x/y.asm", "/a%20b"] {
            assert_eq!(uri_to_path(&path_to_uri(p)).as_deref(), Some(p));
        }
        assert_eq!(path_to_uri("C:\\x y"), "file:///C:/x%20y");
    }
}

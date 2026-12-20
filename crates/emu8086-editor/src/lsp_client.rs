use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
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

pub struct LspClient {
    child: Child,
    stdin: ChildStdin,
    next_id: i64,
    pending: Arc<Mutex<HashMap<i64, mpsc::Sender<Value>>>>,
    diagnostics: Arc<Mutex<HashMap<String, Vec<(u32, String, String)>>>>,
}

impl LspClient {
    pub fn find_binary() -> Option<PathBuf> {
        if let Ok(exe) = std::env::current_exe() {
            if let Some(dir) = exe.parent() {
                let candidate = dir.join(if cfg!(windows) {
                    "emu8086-lsp.exe"
                } else {
                    "emu8086-lsp"
                });
                if candidate.is_file() {
                    return Some(candidate);
                }
            }
        }
        Some(PathBuf::from("emu8086-lsp"))
    }

    pub fn spawn_auto() -> Result<Self, String> {
        Self::spawn_auto_with_locale(None)
    }

    /// Like `spawn_auto`, passing `--locale <en|tr>` to the server when given.
    pub fn spawn_auto_with_locale(locale: Option<&str>) -> Result<Self, String> {
        let bin = Self::find_binary().ok_or_else(|| "emu8086-lsp not found".to_string())?;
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

        let stdin = child.stdin.take().ok_or("Missing stdin")?;
        let stdout = child.stdout.take().ok_or("Missing stdout")?;

        let pending: Arc<Mutex<HashMap<i64, mpsc::Sender<Value>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let diagnostics: Arc<Mutex<HashMap<String, Vec<(u32, String, String)>>>> =
            Arc::new(Mutex::new(HashMap::new()));

        let pending_bg = Arc::clone(&pending);
        let diags_bg = Arc::clone(&diagnostics);
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            while let Some(msg) = read_lsp_message(&mut reader) {
                if let Some(id) = msg.get("id").and_then(|v| v.as_i64()) {
                    if let Ok(mut map) = pending_bg.lock() {
                        if let Some(tx) = map.remove(&id) {
                            let _ = tx.send(msg);
                        }
                    }
                } else if msg.get("method").and_then(|m| m.as_str())
                    == Some("textDocument/publishDiagnostics")
                {
                    if let Some(params) = msg.get("params") {
                        let uri = params
                            .get("uri")
                            .and_then(|u| u.as_str())
                            .unwrap_or("")
                            .to_string();
                        let list = params
                            .get("diagnostics")
                            .and_then(|d| d.as_array())
                            .map(|arr| {
                                arr.iter()
                                    .map(|d| {
                                        let line = d["range"]["start"]["line"]
                                            .as_u64()
                                            .unwrap_or(0)
                                            as u32
                                            + 1;
                                        let msg = d["message"]
                                            .as_str()
                                            .unwrap_or("")
                                            .to_string();
                                        let sev = if d["severity"].as_u64() == Some(2) {
                                            "warning"
                                        } else {
                                            "error"
                                        }
                                        .to_string();
                                        (line, sev, msg)
                                    })
                                    .collect()
                            })
                            .unwrap_or_default();
                        if let Ok(mut dmap) = diags_bg.lock() {
                            dmap.insert(uri, list);
                        }
                    }
                }
            }
        });

        let mut client = Self {
            child,
            stdin,
            next_id: 1,
            pending,
            diagnostics,
        };
        client.initialize()?;
        Ok(client)
    }

    fn send_raw(&mut self, msg: &Value) -> Result<(), String> {
        let body = serde_json::to_string(msg).map_err(|e| e.to_string())?;
        let header = format!("Content-Length: {}\r\n\r\n", body.len());
        self.stdin
            .write_all(header.as_bytes())
            .and_then(|_| self.stdin.write_all(body.as_bytes()))
            .and_then(|_| self.stdin.flush())
            .map_err(|e| e.to_string())
    }

    pub fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        let id = self.next_id;
        self.next_id += 1;
        let (tx, rx): (mpsc::Sender<Value>, Receiver<Value>) = mpsc::channel();
        if let Ok(mut map) = self.pending.lock() {
            map.insert(id, tx);
        }
        let req = json!({
            "jsonrpc": "2.0",
            "id": id,
            "method": method,
            "params": params
        });
        if let Err(e) = self.send_raw(&req) {
            if let Ok(mut map) = self.pending.lock() {
                map.remove(&id);
            }
            return Err(e);
        }
        let resp = match rx.recv_timeout(Duration::from_secs(3)) {
            Ok(v) => v,
            Err(_) => {
                if let Ok(mut map) = self.pending.lock() {
                    map.remove(&id);
                }
                return Err(format!("LSP timeout for {}", method));
            }
        };
        if let Some(err) = resp.get("error") {
            return Err(format!("LSP error: {}", err));
        }
        Ok(resp.get("result").cloned().unwrap_or(Value::Null))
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
                "capabilities": {}
            }),
        )?;
        self.notify("initialized", json!({}))?;
        Ok(res)
    }

    pub fn did_open(&mut self, uri: &str, text: &str) -> Result<(), String> {
        self.notify(
            "textDocument/didOpen",
            json!({
                "textDocument": {
                    "uri": uri,
                    "languageId": "asm8086",
                    "version": 1,
                    "text": text
                }
            }),
        )
    }

    pub fn did_change_full(&mut self, uri: &str, version: i32, text: &str) -> Result<(), String> {
        self.notify(
            "textDocument/didChange",
            json!({
                "textDocument": { "uri": uri, "version": version },
                "contentChanges": [{ "text": text }]
            }),
        )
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

    pub fn cached_diagnostics(&self, uri: &str) -> Vec<(u32, String, String)> {
        self.diagnostics
            .lock()
            .ok()
            .and_then(|m| m.get(uri).cloned())
            .unwrap_or_default()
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

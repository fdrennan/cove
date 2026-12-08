//! One language server, for one ask: started, initialized, told the file,
//! asked, shut down. What formats and checks HTML, CSS and JSON (VS Code's
//! own servers, shipped in the stack's code-server) and what `cove tools
//! matrix` uses to prove a server answers. The editor's long-lived servers
//! are host/lsp.rs; this is the plain path, a server start (~0.3 s for node)
//! per ask.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc;
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use super::Lang;
use crate::api::{Diagnostic, ToolRun};

pub(crate) struct Session {
    child: Child,
    stdin: ChildStdin,
    next: i64,
    rx: mpsc::Receiver<Value>,
    /// Notifications that arrived while waiting for an answer.
    pub notes: Vec<Value>,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn send(stdin: &mut ChildStdin, v: &Value) -> Result<(), String> {
    let body = v.to_string();
    stdin.write_all(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).and_then(|_| stdin.flush()).map_err(|e| format!("language server: {e}"))
}

impl Session {
    /// The server `shell` starts, initialized for `dir`; its answer to
    /// `initialize` (its capabilities) is the second value.
    pub(crate) fn start(shell: &str, dir: &Path, init_options: Value) -> Result<(Session, Value), String> {
        let mut child = Command::new("bash").args(["-c", shell]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(|e| format!("language server: {e}"))?;
        let stdin = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || loop {
            let mut len = 0usize;
            loop {
                let mut line = String::new();
                if out.read_line(&mut line).unwrap_or(0) == 0 {
                    return;
                }
                let l = line.trim();
                if l.is_empty() {
                    break;
                }
                if let Some(n) = l.strip_prefix("Content-Length:") {
                    len = n.trim().parse().unwrap_or(0);
                }
            }
            let mut buf = vec![0; len];
            if out.read_exact(&mut buf).is_err() {
                return;
            }
            if let Ok(v) = serde_json::from_slice::<Value>(&buf) {
                if tx.send(v).is_err() {
                    return;
                }
            }
        });
        let mut s = Session { child, stdin, next: 0, rx, notes: Vec::new() };
        let root = crate::host::lsp::uri(dir);
        let caps = json!({
            "textDocument": {
                "synchronization": { "didSave": true },
                "completion": { "completionItem": { "snippetSupport": false } },
                "hover": { "contentFormat": ["markdown", "plaintext"] },
                "formatting": {}, "rangeFormatting": {},
                "publishDiagnostics": { "relatedInformation": false },
                "diagnostic": { "dynamicRegistration": false }
            },
            "workspace": { "configuration": true, "workspaceFolders": true }
        });
        let init = s.request("initialize", json!({ "processId": std::process::id(), "rootUri": root, "workspaceFolders": [{ "uri": root, "name": "project" }], "capabilities": caps, "initializationOptions": init_options }), Duration::from_secs(60))?;
        s.notify("initialized", json!({}))?;
        Ok((s, init))
    }

    pub(crate) fn notify(&mut self, method: &str, params: Value) -> Result<(), String> {
        send(&mut self.stdin, &json!({ "jsonrpc": "2.0", "method": method, "params": params }))
    }

    /// Answers the server's own requests (workspace/configuration and the
    /// like) as it waits: VS Code's servers stop and wait on them.
    fn answer(&mut self, m: &Value) -> Result<(), String> {
        let result = match m["method"].as_str() {
            // VS Code's CSS server lints only with settings in hand; null
            // reads as "validation off" and it answers with nothing.
            Some("workspace/configuration") => m["params"]["items"].as_array().map(|items| items.iter().map(|i| match i["section"].as_str() {
                Some("css" | "scss" | "less") => json!({ "validate": true, "lint": {} }),
                _ => Value::Null,
            }).collect()).unwrap_or(json!([null])),
            _ => Value::Null,
        };
        send(&mut self.stdin, &json!({ "jsonrpc": "2.0", "id": m["id"], "result": result }))
    }

    pub(crate) fn request(&mut self, method: &str, params: Value, wait: Duration) -> Result<Value, String> {
        self.next += 1;
        let id = self.next;
        send(&mut self.stdin, &json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        let t0 = Instant::now();
        loop {
            let left = wait.checked_sub(t0.elapsed()).ok_or_else(|| format!("language server: no answer to {method} in {} s", wait.as_secs()))?;
            let m = self.rx.recv_timeout(left).map_err(|_| format!("language server: no answer to {method} in {} s (or it exited)", wait.as_secs()))?;
            if m.get("method").is_some() && m.get("id").is_some() {
                self.answer(&m)?;
            } else if m.get("method").is_some() {
                self.notes.push(m);
            } else if m["id"] == json!(id) {
                if let Some(e) = m.get("error") {
                    return Err(format!("language server: {method}: {}", e["message"].as_str().unwrap_or("error")));
                }
                return Ok(m["result"].clone());
            }
        }
    }

    /// Notifications until `until` holds of one, or `wait` passes.
    pub(crate) fn wait_note(&mut self, wait: Duration, until: impl Fn(&Value) -> bool) -> Option<Value> {
        if let Some(i) = self.notes.iter().position(&until) {
            return Some(self.notes.remove(i));
        }
        let t0 = Instant::now();
        while let Some(left) = wait.checked_sub(t0.elapsed()) {
            let m = self.rx.recv_timeout(left).ok()?;
            if m.get("method").is_some() && m.get("id").is_some() {
                let _ = self.answer(&m);
            } else if until(&m) {
                return Some(m);
            } else {
                self.notes.push(m);
            }
        }
        None
    }

    pub(crate) fn open(&mut self, path: &Path, language_id: &str, text: &str) -> Result<String, String> {
        let uri = crate::host::lsp::uri(path);
        self.notify("textDocument/didOpen", json!({ "textDocument": { "uri": uri, "languageId": language_id, "version": 1, "text": text } }))?;
        Ok(uri)
    }

    pub(crate) fn shutdown(mut self) {
        let _ = self.request("shutdown", Value::Null, Duration::from_secs(5));
        let _ = self.notify("exit", Value::Null);
    }
}

/// The LSP languageId of a file (the extension, as VS Code's servers name it).
pub(crate) fn language_id(lang: &Lang, path: &Path) -> String {
    match (lang.id.as_str(), path.extension().and_then(|e| e.to_str()).unwrap_or("")) {
        ("css", e @ ("scss" | "less")) => e.into(),
        ("json", "jsonc") => "jsonc".into(),
        ("r", _) => "r".into(),
        (id, _) => id.into(),
    }
}

/// VS Code's servers format only when told they may (`provideFormatter`).
fn init_options(lang: &Lang) -> Value {
    match lang.id.as_str() {
        "html" => json!({ "provideFormatter": true, "embeddedLanguages": { "css": true, "javascript": true } }),
        "css" | "json" => json!({ "provideFormatter": true }),
        _ => Value::Null,
    }
}

/// A UTF-16 position (LSP's) as a byte offset in `text`.
fn offset(text: &str, line: u64, character: u64) -> usize {
    let mut at = 0;
    for (i, l) in text.split_inclusive('\n').enumerate() {
        if i as u64 == line {
            let mut units = 0u64;
            for (b, c) in l.char_indices() {
                if units >= character || c == '\n' {
                    return at + b;
                }
                units += c.len_utf16() as u64;
            }
            return at + l.trim_end_matches('\n').len();
        }
        at += l.len();
    }
    text.len()
}

/// TextEdits applied to `text`, last first so earlier offsets hold.
pub(crate) fn apply(text: &str, edits: &[Value]) -> String {
    let mut spans: Vec<(usize, usize, String)> = edits
        .iter()
        .map(|e| {
            let r = &e["range"];
            let a = offset(text, r["start"]["line"].as_u64().unwrap_or(0), r["start"]["character"].as_u64().unwrap_or(0));
            let b = offset(text, r["end"]["line"].as_u64().unwrap_or(0), r["end"]["character"].as_u64().unwrap_or(0));
            (a, b.max(a), e["newText"].as_str().unwrap_or("").to_owned())
        })
        .collect();
    spans.sort_by(|x, y| y.0.cmp(&x.0));
    let mut s = text.to_owned();
    for (a, b, t) in spans {
        s.replace_range(a..b, &t);
    }
    s
}

pub(crate) fn format(lang: &Lang, shell: &str, dir: &Path, path: &Path, text: &str) -> Result<ToolRun, String> {
    let t0 = Instant::now();
    let (mut s, _) = Session::start(shell, dir, init_options(lang))?;
    let uri = s.open(path, &language_id(lang, path), text)?;
    let edits = s.request("textDocument/formatting", json!({ "textDocument": { "uri": uri }, "options": { "tabSize": 2, "insertSpaces": true } }), Duration::from_secs(30))?;
    s.shutdown();
    let out = apply(text, edits.as_array().map(Vec::as_slice).unwrap_or(&[]));
    Ok(ToolRun { ok: true, text: Some(out), seconds: t0.elapsed().as_secs_f32(), ..Default::default() })
}

pub(crate) fn diagnose(lang: &Lang, shell: &str, dir: &Path, path: &Path, text: &str) -> Result<ToolRun, String> {
    let t0 = Instant::now();
    let (mut s, init) = Session::start(shell, dir, init_options(lang))?;
    let uri = s.open(path, &language_id(lang, path), text)?;
    // Servers that offer pull diagnostics (VS Code's CSS server) are asked;
    // the rest push them after didOpen (JSON, rust-analyzer).
    let found = if init["capabilities"]["diagnosticProvider"].is_object() {
        match s.request("textDocument/diagnostic", json!({ "textDocument": { "uri": uri } }), Duration::from_secs(15)) {
            Ok(r) => Some(r["items"].clone()),
            Err(e) => return Ok(ToolRun { ok: false, output: e, seconds: t0.elapsed().as_secs_f32(), ..Default::default() }),
        }
    } else {
        s.wait_note(Duration::from_secs(15), |m| m["method"] == "textDocument/publishDiagnostics" && m["params"]["uri"] == json!(uri)).map(|n| n["params"]["diagnostics"].clone())
    };
    s.shutdown();
    let Some(found) = found else { return Ok(ToolRun { ok: false, output: "the language server sent no diagnostics within 15 s".into(), seconds: t0.elapsed().as_secs_f32(), ..Default::default() }) };
    let shown = path.strip_prefix(dir).unwrap_or(path).display().to_string();
    let diagnostics: Vec<Diagnostic> = found.as_array().cloned().unwrap_or_default().iter().map(|d| Diagnostic {
        line: d["range"]["start"]["line"].as_u64().unwrap_or(0) as u32 + 1,
        column: d["range"]["start"]["character"].as_u64().unwrap_or(0) as u32 + 1,
        severity: match d["severity"].as_u64() { Some(1) => "error", Some(2) => "warning", _ => "info" }.into(),
        message: d["message"].as_str().unwrap_or("").into(),
        code: d["code"].as_str().map(str::to_owned).or_else(|| d["code"].as_u64().map(|c| c.to_string())).unwrap_or_default(),
        source: d["source"].as_str().unwrap_or("").into(),
        file: shown.clone(),
    }).collect();
    let ok = !diagnostics.iter().any(|d| d.severity == "error");
    Ok(ToolRun { ok, diagnostics, seconds: t0.elapsed().as_secs_f32(), ..Default::default() })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_apply_last_first_and_count_utf16() {
        let t = "a  =  1\nb=é2\n";
        let e = vec![
            json!({ "range": { "start": { "line": 0, "character": 1 }, "end": { "line": 0, "character": 3 } }, "newText": " " }),
            json!({ "range": { "start": { "line": 0, "character": 4 }, "end": { "line": 0, "character": 6 } }, "newText": " " }),
            json!({ "range": { "start": { "line": 1, "character": 3 }, "end": { "line": 1, "character": 3 } }, "newText": " " }),
        ];
        assert_eq!(apply(t, &e), "a = 1\nb=é 2\n");
    }
}

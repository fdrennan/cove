//! TypeScript and JavaScript completion from tsserver, the language service
//! VS Code itself uses (TypeScript 5.8, shipped in the stack's code-server;
//! the registry's `completion` role). It speaks its own protocol, not LSP:
//! a request is one JSON line on stdin, an answer comes back with a
//! Content-Length header and the request's `seq` as its `request_seq`.
//!
//! One tsserver per project, as lsp.rs keeps its servers: started by the
//! first ask, told the editor's text before each, gone after IDLE. A file
//! outside a tsconfig/jsconfig is an inferred project, which still has the
//! DOM and the standard library: `document.que` offers `querySelector`.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::api::Completion;
use crate::host::toolchain;

const IDLE: Duration = Duration::from_secs(10 * 60);
const MAX: usize = 2;
/// The first ask in a project reads the standard library's declarations.
const WAIT: Duration = Duration::from_secs(6);

type Waiting = Arc<Mutex<HashMap<i64, mpsc::Sender<Value>>>>;

struct Server {
    child: Child,
    stdin: ChildStdin,
    seq: i64,
    waiting: Waiting,
    /// Each open file's text, as tsserver was last told it.
    open: HashMap<String, String>,
    used: Instant,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn servers() -> &'static Mutex<HashMap<PathBuf, Server>> {
    static S: OnceLock<Mutex<HashMap<PathBuf, Server>>> = OnceLock::new();
    S.get_or_init(|| {
        std::thread::spawn(|| loop {
            std::thread::sleep(Duration::from_secs(60));
            servers().lock().unwrap().retain(|_, s| s.used.elapsed() < IDLE);
        });
        Mutex::default()
    })
}

/// The files tsserver answers for: the registry's TypeScript and JavaScript.
pub(crate) fn served(path: &Path) -> Option<&'static toolchain::Lang> {
    let lang = toolchain::language_of(path)?;
    let role = toolchain::role(lang, "completion")?;
    (role.get("via").and_then(Value::as_str) == Some("tsserver")).then_some(lang)
}

fn script_kind(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()).unwrap_or("") {
        "tsx" => "TSX",
        "jsx" => "JSX",
        "js" | "mjs" | "cjs" => "JS",
        _ => "TS",
    }
}

impl Server {
    fn start(lang: &toolchain::Lang, root: &Path) -> Result<Server, String> {
        let role = toolchain::role(lang, "completion").ok_or("no tsserver described")?;
        let run = role.get("run").and_then(Value::as_str).unwrap_or("");
        let shell = toolchain::shell(lang, role, &format!("exec {run}"), root, None)?;
        let mut child = Command::new("bash")
            .args(["-c", &format!("set +u; {shell}")])
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("tsserver: {e}"))?;
        let stdin = child.stdin.take().ok_or("tsserver: no stdin")?;
        let out = child.stdout.take().ok_or("tsserver: no stdout")?;
        let waiting: Waiting = Default::default();
        let w = waiting.clone();
        std::thread::spawn(move || {
            let mut r = BufReader::new(out);
            loop {
                let mut len = 0usize;
                loop {
                    let mut h = String::new();
                    match r.read_line(&mut h) {
                        Ok(0) | Err(_) => return,
                        Ok(_) => {}
                    }
                    let h = h.trim();
                    if h.is_empty() {
                        break;
                    }
                    if let Some(n) = h.strip_prefix("Content-Length:") {
                        len = n.trim().parse().unwrap_or(0);
                    }
                }
                let mut buf = vec![0; len];
                if r.read_exact(&mut buf).is_err() {
                    return;
                }
                let Ok(v) = serde_json::from_slice::<Value>(&buf) else { continue };
                if v["type"] == "response" {
                    if let Some(tx) = v["request_seq"].as_i64().and_then(|i| w.lock().unwrap().remove(&i)) {
                        let _ = tx.send(v);
                    }
                }
            }
        });
        Ok(Server { child, stdin, seq: 0, waiting, open: HashMap::new(), used: Instant::now() })
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn request(&mut self, command: &str, arguments: Value, wait: Duration) -> Result<Value, String> {
        self.seq += 1;
        let seq = self.seq;
        let (tx, rx) = mpsc::channel();
        self.waiting.lock().unwrap().insert(seq, tx);
        let line = json!({"seq": seq, "type": "request", "command": command, "arguments": arguments}).to_string();
        self.stdin.write_all(format!("{line}\n").as_bytes()).and_then(|_| self.stdin.flush()).map_err(|e| format!("tsserver: {e}"))?;
        match rx.recv_timeout(wait) {
            Ok(v) if v["success"] == true => Ok(v["body"].clone()),
            Ok(v) => Err(format!("tsserver: {}", v["message"].as_str().unwrap_or("refused"))),
            Err(_) => {
                self.waiting.lock().unwrap().remove(&seq);
                Err("tsserver is still reading the project - ask again in a moment".into())
            }
        }
    }

    /// What the editor has: the file opened with it, or its old text replaced
    /// whole.
    fn tell(&mut self, file: &Path, root: &Path, text: &str) -> Result<(), String> {
        let f = file.display().to_string();
        let args = match self.open.get(&f) {
            None => json!({"openFiles": [{"file": f, "fileContent": text, "scriptKindName": script_kind(file), "projectRootPath": root.display().to_string()}]}),
            Some(old) if old == text => return Ok(()),
            Some(old) => {
                let (lines, last) = (old.split('\n').count(), old.rsplit('\n').next().unwrap_or(""));
                let end = json!({"line": lines, "offset": last.encode_utf16().count() + 1});
                json!({"changedFiles": [{"fileName": f, "textChanges": [{"start": {"line": 1, "offset": 1}, "end": end, "newText": text}]}]})
            }
        };
        self.request("updateOpen", args, WAIT)?;
        self.open.insert(f, text.to_owned());
        Ok(())
    }
}

/// Completions at line `row`, character `col` of the TypeScript or
/// JavaScript file at `path`, whose text in the editor is `text`.
pub fn complete(path: &str, text: &str, row: usize, col: usize) -> Result<Completion, String> {
    let file = PathBuf::from(path);
    let lang = served(&file).ok_or("tsserver does not answer for this kind of file")?;
    let root = toolchain::project_dir(&file, lang);
    let mut all = servers().lock().unwrap();
    all.retain(|_, s| s.used.elapsed() < IDLE && s.alive());
    if !all.contains_key(&root) {
        while all.len() >= MAX {
            let Some(oldest) = all.iter().min_by_key(|(_, s)| s.used).map(|(k, _)| k.clone()) else { break };
            all.remove(&oldest);
        }
        all.insert(root.clone(), Server::start(lang, &root)?);
    }
    let s = all.get_mut(&root).expect("just put there");
    s.used = Instant::now();
    s.tell(&file, &root, text)?;
    let line = text.split('\n').nth(row).unwrap_or("");
    let offset: usize = line.chars().take(col).map(char::len_utf16).sum::<usize>() + 1;
    let body = s.request(
        "completionInfo",
        json!({"file": path, "line": row + 1, "offset": offset, "includeExternalModuleExports": false, "includeInsertTextCompletions": true}),
        WAIT,
    )?;
    Ok(crate::host::lsp::items(&as_lsp(&body), line, col))
}

/// tsserver's entries in LSP's shape, so lsp.rs `items` cuts them alike:
/// a replacementSpan (1-based offset) is the item's range.
fn as_lsp(body: &Value) -> Value {
    let items: Vec<Value> = body["entries"]
        .as_array()
        .map(|es| {
            es.iter()
                .map(|e| {
                    let text = e["insertText"].as_str().or(e["name"].as_str()).unwrap_or("");
                    let detail = match e["kindModifiers"].as_str().filter(|m| !m.is_empty()) {
                        Some(m) => format!("{} · {m}", e["kind"].as_str().unwrap_or("")),
                        None => e["kind"].as_str().unwrap_or("").to_owned(),
                    };
                    let mut it = json!({"label": e["name"], "insertText": text, "sortText": format!("{}{}", e["sortText"].as_str().unwrap_or("9"), e["name"].as_str().unwrap_or("")), "detail": detail});
                    if let Some(at) = e["replacementSpan"]["start"]["offset"].as_u64() {
                        it["textEdit"] = json!({"newText": text, "range": {"start": {"character": at - 1}}});
                    }
                    it
                })
                .collect()
        })
        .unwrap_or_default();
    json!({"items": items})
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn entries_become_items_in_sort_order() {
        let body = json!({"entries": [
            {"name": "querySelectorAll", "kind": "method", "kindModifiers": "declare", "sortText": "11"},
            {"name": "querySelector", "kind": "method", "kindModifiers": "declare", "sortText": "11"},
            {"name": "body", "kind": "property", "sortText": "11"}
        ]});
        let c = crate::host::lsp::items(&super::as_lsp(&body), "document.que", 12);
        assert_eq!(c.start, 9);
        assert_eq!(c.items, vec!["querySelector", "querySelectorAll"]);
        assert_eq!(c.detail[0], "method · declare");
    }

    /// The stack's tsserver on a plain .ts and .js file (`cargo test
    /// tsserver_live -- --ignored`): the DOM, a local name, a string method.
    #[test]
    #[ignore]
    fn tsserver_live() {
        let d = std::env::temp_dir().join(format!("cove-ts-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let ask = |name: &str, text: &str, row: usize, col: usize| {
            let f = d.join(name);
            std::fs::write(&f, text).unwrap();
            let mut got = Vec::new();
            for _ in 0..6 {
                match super::complete(&f.display().to_string(), text, row, col) {
                    Ok(c) if !c.items.is_empty() => {
                        got = c.items;
                        break;
                    }
                    _ => std::thread::sleep(std::time::Duration::from_secs(1)),
                }
            }
            got
        };
        let ts = "const penguins: string = 'x';\npenguins.toUpp\ndocument.que\n";
        let s = ask("a.ts", ts, 1, 14);
        let dom = ask("a.ts", ts, 2, 12);
        let js = ask("b.js", "const flock = [1, 2];\nfl\n", 1, 2);
        let _ = std::fs::remove_dir_all(&d);
        assert!(s.iter().any(|i| i == "toUpperCase"), "{s:?}");
        assert!(dom.iter().any(|i| i == "querySelector"), "{dom:?}");
        assert!(js.iter().any(|i| i == "flock"), "{js:?}");
    }
}

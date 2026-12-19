//! The editor's language servers (operator, 2026-11-01: "the expected
//! interactivity expected of a modern ide - file watcher for its file type,
//! complete text within context of file, arg completion, etc"; 2026-12-19:
//! "fully featured scss and css code completion in cove, really for all
//! languages"). R, Python, Julia and the shell complete in their sessions
//! (kernel.rs `complete`). Every other language the toolchain registry gives a
//! working `language_server` answers here: rust-analyzer, VS Code's CSS / SCSS /
//! Less, HTML and JSON servers (shipped in the stack's code-server), clangd for
//! C and C++. TypeScript and JavaScript go to tsserver (tsserver.rs), which is
//! not LSP. The registry is the one list: a language gains completion here the
//! day it gains a server there.
//!
//! One server per (language, project), started by the first completion asked
//! in it, told the file's text before each ask, and stopped after IDLE without
//! one. At most MAX of a language run: rust-analyzer holds the crate's index in
//! memory.
//!
//! rust-analyzer runs with build scripts and proc-macros off: they compile and
//! run code, and on a shared machine that memory goes to people's work first.
//! Completion of what a derive adds is the cost.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::api::Completion;
use crate::host::toolchain::{self, Lang};

const IDLE: Duration = Duration::from_secs(10 * 60);
const MAX: usize = 2;
/// How long one completion waits: past it, the project is still being read.
const WAIT: Duration = Duration::from_secs(4);

type Waiting = Arc<Mutex<HashMap<i64, mpsc::Sender<Value>>>>;

struct Server {
    child: Child,
    stdin: Arc<Mutex<ChildStdin>>,
    next: i64,
    waiting: Waiting,
    /// Each open file's version, as the server was last told it.
    versions: HashMap<String, i64>,
    used: Instant,
    /// What the server calls itself in an error: "rust-analyzer", "clangd" …
    name: String,
}

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// Every running server, by language id and project folder.
fn servers() -> &'static Mutex<HashMap<(String, PathBuf), Server>> {
    static S: OnceLock<Mutex<HashMap<(String, PathBuf), Server>>> = OnceLock::new();
    S.get_or_init(|| {
        // Idle ones go, whether or not anything is asked again.
        std::thread::spawn(|| loop {
            std::thread::sleep(Duration::from_secs(60));
            servers().lock().unwrap().retain(|_, s| s.used.elapsed() < IDLE);
        });
        Mutex::default()
    })
}

/// A file:// URI, its path percent-encoded where it must be.
pub(crate) fn uri(p: &Path) -> String {
    let s = p.display().to_string();
    let enc: String = s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"/-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect();
    format!("file://{enc}")
}

fn write(stdin: &Mutex<ChildStdin>, v: &Value) -> Result<(), String> {
    let body = v.to_string();
    let mut w = stdin.lock().unwrap();
    w.write_all(format!("Content-Length: {}\r\n\r\n{body}", body.len()).as_bytes()).and_then(|_| w.flush()).map_err(|e| format!("language server: {e}"))
}

/// What a server asks of the editor, answered. VS Code's servers wait on
/// workspace/configuration and, given null, turn completion and checks off.
pub(crate) fn answer_request(method: &str, params: &Value) -> Value {
    match method {
        "workspace/configuration" => params["items"]
            .as_array()
            .map(|items| {
                items
                    .iter()
                    .map(|i| match i["section"].as_str() {
                        Some("css" | "scss" | "less") => json!({
                            "validate": true,
                            "lint": {},
                            "completion": { "triggerPropertyValueCompletion": true, "completePropertyWithSemicolon": true },
                            "hover": { "documentation": true, "references": true }
                        }),
                        Some("html") => json!({ "suggest": { "html5": true }, "autoClosingTags": true }),
                        Some("json") => json!({ "validate": { "enable": true } }),
                        _ => Value::Null,
                    })
                    .collect()
            })
            .unwrap_or(json!([null])),
        _ => Value::Null,
    }
}

/// Reads a server's messages: an answer goes to whoever waits on its id; a
/// request of the server's own is answered (answer_request) so it never waits
/// on us; notifications (progress, diagnostics) are let go.
fn read(out: impl Read + Send + 'static, waiting: Waiting, stdin: Arc<Mutex<ChildStdin>>) {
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
            let Some(id) = v.get("id").filter(|i| !i.is_null()) else { continue };
            if let Some(method) = v.get("method").and_then(Value::as_str) {
                let _ = write(&stdin, &json!({"jsonrpc": "2.0", "id": id, "result": answer_request(method, &v["params"])}));
            } else if let Some(tx) = id.as_i64().and_then(|i| waiting.lock().unwrap().remove(&i)) {
                let _ = tx.send(v);
            }
        }
    });
}

/// What each server is told it may do at start.
fn init_options(lang: &str) -> Value {
    match lang {
        "rust" => json!({
            "checkOnSave": false,
            "cargo": {"buildScripts": {"enable": false}},
            "procMacro": {"enable": false},
            "cachePriming": {"enable": false}
        }),
        "html" => json!({ "embeddedLanguages": { "css": true, "javascript": true } }),
        _ => Value::Null,
    }
}

impl Server {
    fn start(lang: &Lang, root: &Path) -> Result<Server, String> {
        let role = toolchain::role(lang, "language_server").ok_or("no language server described")?;
        if let Some(why) = toolchain::missing(Some(role)) {
            return Err(why);
        }
        let name = toolchain::tool_name(role);
        let run = role.get("run").and_then(Value::as_str).unwrap_or("");
        // exec: the server is the child, so dropping the Server stops it.
        let shell = toolchain::shell(lang, role, &format!("exec {run}"), root, None)?;
        let mut child = Command::new("bash")
            .args(["-c", &format!("set +u; {shell}")])
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{name}: {e}"))?;
        let stdin = Arc::new(Mutex::new(child.stdin.take().ok_or("language server: no stdin")?));
        let waiting: Waiting = Default::default();
        read(child.stdout.take().ok_or("language server: no stdout")?, waiting.clone(), stdin.clone());
        let mut s = Server { child, stdin, next: 1, waiting, versions: HashMap::new(), used: Instant::now(), name: name.clone() };
        let init = json!({
            "processId": std::process::id(),
            "rootUri": uri(root),
            // rust-analyzer loads a project only from the workspace folders:
            // rootUri alone answered every completion with null.
            "workspaceFolders": [{"uri": uri(root), "name": root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()}],
            "capabilities": {
                "textDocument": {
                    "synchronization": {"dynamicRegistration": false},
                    "completion": {
                        "completionItem": {"snippetSupport": false, "labelDetailsSupport": true, "documentationFormat": ["plaintext"]},
                        "contextSupport": true
                    }
                },
                "workspace": {"configuration": true, "workspaceFolders": true}
            },
            "initializationOptions": init_options(&lang.id)
        });
        s.request("initialize", init, Duration::from_secs(30)).map_err(|e| if e.contains("still") { format!("{name} did not start (is its stack module there?)") } else { e })?;
        s.notify("initialized", json!({}))?;
        Ok(s)
    }

    fn alive(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        write(&self.stdin, &json!({"jsonrpc": "2.0", "method": method, "params": params}))
    }

    fn request(&mut self, method: &str, params: Value, wait: Duration) -> Result<Value, String> {
        let id = self.next;
        self.next += 1;
        let (tx, rx) = mpsc::channel();
        self.waiting.lock().unwrap().insert(id, tx);
        write(&self.stdin, &json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}))?;
        match rx.recv_timeout(wait) {
            Ok(v) => match v.get("error") {
                Some(e) => Err(format!("{}: {}", self.name, e["message"].as_str().unwrap_or("refused"))),
                None => Ok(v["result"].clone()),
            },
            Err(_) => {
                self.waiting.lock().unwrap().remove(&id);
                Err(format!("{} is still reading the project - ask again in a moment", self.name))
            }
        }
    }

    /// What the editor has, told as the file's newest version.
    fn tell(&mut self, uri: &str, language_id: &str, text: &str) -> Result<(), String> {
        match self.versions.get_mut(uri) {
            None => {
                self.versions.insert(uri.to_owned(), 1);
                self.notify("textDocument/didOpen", json!({"textDocument": {"uri": uri, "languageId": language_id, "version": 1, "text": text}}))
            }
            Some(v) => {
                *v += 1;
                let v = *v;
                self.notify("textDocument/didChange", json!({"textDocument": {"uri": uri, "version": v}, "contentChanges": [{"text": text}]}))
            }
        }
    }
}

/// The language a file's server speaks, when the registry gives it one that
/// is not missing.
pub(crate) fn served(path: &Path) -> Option<&'static Lang> {
    let lang = toolchain::language_of(path)?;
    let role = toolchain::role(lang, "language_server")?;
    toolchain::missing(Some(role)).is_none().then_some(lang)
}

/// Completions at line `row`, character `col` of the file at `path`, whose
/// text in the editor is `text` (saved or not), from its language's server.
pub fn complete(path: &str, text: &str, row: usize, col: usize) -> Result<Completion, String> {
    let file = PathBuf::from(path);
    let lang = served(&file).ok_or("no language server for this kind of file")?;
    let root = toolchain::project_dir(&file, lang);
    if lang.id == "rust" && !root.join("Cargo.toml").is_file() {
        return Err("not in a Cargo crate: no Cargo.toml above this file".into());
    }
    let key = (lang.id.clone(), root.clone());
    let mut all = servers().lock().unwrap();
    all.retain(|_, s| s.used.elapsed() < IDLE && s.alive());
    if !all.contains_key(&key) {
        while all.keys().filter(|(l, _)| *l == lang.id).count() >= MAX {
            let Some(oldest) = all.iter().filter(|((l, _), _)| *l == lang.id).min_by_key(|(_, s)| s.used).map(|(k, _)| k.clone()) else { break };
            all.remove(&oldest);
        }
        all.insert(key.clone(), Server::start(lang, &root)?);
    }
    let s = all.get_mut(&key).expect("just put there");
    s.used = Instant::now();
    let u = uri(&file);
    s.tell(&u, &toolchain::lsp_once::language_id(lang, &file), text)?;
    let line = text.split('\n').nth(row).unwrap_or("");
    // LSP counts a line's characters in UTF-16 units.
    let character: usize = line.chars().take(col).map(char::len_utf16).sum();
    let got = s.request("textDocument/completion", json!({"textDocument": {"uri": u}, "position": {"line": row, "character": character}, "context": {"triggerKind": 1}}), WAIT)?;
    Ok(items(&got, line, col))
}

/// A UTF-16 column (LSP's) of `line` as a character column.
fn char_col(line: &str, utf16: u64) -> usize {
    let mut units = 0u64;
    for (i, c) in line.chars().enumerate() {
        if units >= utf16 {
            return i;
        }
        units += c.len_utf16() as u64;
    }
    line.chars().count()
}

/// A snippet as plain text: `${1:name}` keeps `name`, `$1` and `$0` go.
fn unsnippet(s: &str) -> String {
    let mut out = String::new();
    let mut it = s.chars().peekable();
    while let Some(c) = it.next() {
        match c {
            '\\' => {
                if let Some(n) = it.next() {
                    out.push(n);
                }
            }
            '$' if it.peek() == Some(&'{') => {
                it.next();
                let mut inner = String::new();
                let mut depth = 1;
                for n in it.by_ref() {
                    match n {
                        '{' => depth += 1,
                        '}' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                        }
                        _ => {}
                    }
                    inner.push(n);
                }
                // ${1:default} or ${1|a,b|}: the default, or the first choice.
                let body = inner.trim_start_matches(|c: char| c.is_ascii_digit());
                if let Some(d) = body.strip_prefix(':') {
                    out.push_str(&unsnippet(d));
                } else if let Some(ch) = body.strip_prefix('|') {
                    out.push_str(ch.split(',').next().unwrap_or("").trim_end_matches('|'));
                }
            }
            '$' if it.peek().is_some_and(char::is_ascii_digit) => {
                while it.peek().is_some_and(char::is_ascii_digit) {
                    it.next();
                }
            }
            _ => out.push(c),
        }
    }
    out
}

/// The answer as the editor wants it. Each item replaces from its own start
/// (its textEdit's range, else the word being typed: letters, digits, _ and
/// - before the cursor); the list takes the first item's start, and an item
/// that starts later carries the text between. Items that do not begin with
/// what was typed go; the rest keep the server's order.
pub(crate) fn items(got: &Value, line: &str, col: usize) -> Completion {
    let chars: Vec<char> = line.chars().collect();
    let col = col.min(chars.len());
    let mut word = col;
    while word > 0 && (chars[word - 1].is_alphanumeric() || chars[word - 1] == '_' || chars[word - 1] == '-') {
        word -= 1;
    }
    let list = got.get("items").unwrap_or(got).as_array().cloned().unwrap_or_default();
    // LSP 3.17: a range the whole list shares, said once. VS Code's CSS
    // server puts `$primary` and `@include` there, the `$` and `@` inside it.
    let shared = &got["itemDefaults"]["editRange"];
    let mut v: Vec<(String, usize, String, String)> = list
        .iter()
        .filter_map(|it| {
            let edit = &it["textEdit"];
            let raw = edit["newText"].as_str().or(it["insertText"].as_str()).or(it["label"].as_str())?;
            let text = if it["insertTextFormat"] == 2 { unsnippet(raw) } else { raw.to_owned() };
            // A plain range, or the insert half of an insert/replace edit.
            let range = [&edit["range"], &edit["insert"], shared, &shared["insert"]].into_iter().find(|r| r["start"].is_object()).unwrap_or(&Value::Null);
            let start = range["start"]["character"].as_u64().map_or(word, |c| char_col(line, c)).min(col);
            let detail = it["detail"].as_str().or(it["labelDetails"]["detail"].as_str()).or(it["labelDetails"]["description"].as_str()).unwrap_or("").to_owned();
            let sort = it["sortText"].as_str().unwrap_or(&text).to_owned();
            Some((sort, start, text, detail))
        })
        .collect();
    if v.is_empty() {
        return Completion { start: word, items: Vec::new(), detail: Vec::new() };
    }
    v.sort_by(|a, b| a.0.cmp(&b.0));
    let start = v[0].1;
    let mut out: Vec<(String, String)> = Vec::new();
    for (_, s, text, detail) in v {
        if s < start {
            continue;
        }
        let text: String = chars[start..s].iter().collect::<String>() + &text;
        let typed: String = chars[start..col].iter().collect::<String>().to_lowercase();
        if !text.to_lowercase().starts_with(&typed) || out.iter().any(|o| o.0 == text) {
            continue;
        }
        out.push((text, detail));
        if out.len() == 200 {
            break;
        }
    }
    Completion { start, items: out.iter().map(|x| x.0.clone()).collect(), detail: out.into_iter().map(|x| x.1).collect() }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    #[test]
    fn an_answer_is_cut_to_the_word_typed() {
        let got = json!({"isIncomplete": false, "items": [
            {"label": "push", "insertText": "push", "detail": "fn(&mut self, T)", "sortText": "1"},
            {"label": "pop", "insertText": "pop", "detail": "fn(&mut self) -> Option<T>", "sortText": "0"},
            {"label": "push_str(…)", "textEdit": {"newText": "push_str", "range": {"start": {"line": 0, "character": 6}, "end": {"line": 0, "character": 8}}}, "filterText": "push_str", "sortText": "2"}
        ]});
        let c = super::items(&got, "    v.pu", 8);
        assert_eq!(c.start, 6);
        assert_eq!(c.items, vec!["push", "push_str"]);
        assert_eq!(c.detail[0], "fn(&mut self, T)");
    }

    /// SCSS: `$pri` is replaced whole by `$primary` (the server's range starts
    /// at the `$`), and a property's dashes belong to the word.
    #[test]
    fn a_range_says_where_an_item_starts() {
        let got = json!({"items": [
            {"label": "$primary", "textEdit": {"newText": "$primary", "range": {"start": {"line": 0, "character": 9}, "end": {"line": 0, "character": 13}}}, "sortText": "a"}
        ]});
        let c = super::items(&got, "  color: $pri", 13);
        assert_eq!((c.start, c.items.clone()), (9, vec!["$primary".to_owned()]));
        let got = json!({"items": [{"label": "background-color", "insertText": "background-color: ", "sortText": "d"}]});
        let c = super::items(&got, "  background-c", 14);
        assert_eq!((c.start, c.items), (2, vec!["background-color: ".to_owned()]));
        let got = json!({"itemDefaults": {"editRange": {"start": {"line": 4, "character": 2}, "end": {"line": 4, "character": 6}}},
            "items": [{"label": "@include"}, {"label": "@extend"}]});
        let c = super::items(&got, "  @inc", 6);
        assert_eq!((c.start, c.items), (2, vec!["@include".to_owned()]));
    }

    #[test]
    fn a_snippet_is_plain_text() {
        assert_eq!(super::unsnippet("color: $1;$0"), "color: ;");
        assert_eq!(super::unsnippet("@include ${1:mixin}($2)"), "@include mixin()");
        assert_eq!(super::unsnippet("${1|ease,linear|}"), "ease");
        assert_eq!(super::unsnippet("cost \\$5"), "cost $5");
    }

    #[test]
    fn a_file_outside_a_crate_says_so() {
        let e = super::complete("/nonexistent/x/main.rs", "fn main() {}", 0, 3).unwrap_err();
        assert!(e.contains("Cargo"), "{e}");
    }

    #[test]
    fn a_kind_with_no_server_says_so() {
        assert!(super::complete("/tmp/x.yaml", "a: 1", 0, 1).is_err());
    }

    /// A real rust-analyzer from the stack on a two-line crate (`cargo test
    /// rust_analyzer_live -- --ignored`): a local name completes within the
    /// first few asks, as the crate is read.
    #[test]
    #[ignore]
    fn rust_analyzer_live() {
        let d = std::env::temp_dir().join(format!("cove-ra-{}", std::process::id()));
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("Cargo.toml"), "[package]\nname = \"ra\"\nversion = \"0.1.0\"\nedition = \"2021\"\n").unwrap();
        let text = "fn main() {\n    let penguins = 3;\n    peng\n}\n";
        std::fs::write(d.join("src/main.rs"), text).unwrap();
        let f = d.join("src/main.rs").display().to_string();
        let mut got = Vec::new();
        let mut last = String::new();
        for _ in 0..20 {
            match super::complete(&f, text, 2, 8) {
                Ok(c) if !c.items.is_empty() => {
                    got = c.items;
                    break;
                }
                Ok(_) => last = "an empty list".into(),
                Err(e) => last = e,
            }
            std::thread::sleep(std::time::Duration::from_secs(2));
        }
        let _ = std::fs::remove_dir_all(&d);
        assert!(got.iter().any(|i| i == "penguins"), "{got:?} (last: {last})");
    }

    /// The stack's VS Code CSS server on SCSS and CSS (`cargo test
    /// css_server_live -- --ignored`): properties, a property's values, the
    /// file's own variables and mixins, and at-rules.
    #[test]
    #[ignore]
    fn css_server_live() {
        let d = std::env::temp_dir().join(format!("cove-css-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        let ask = |name: &str, text: &str, row: usize, col: usize| {
            let f = d.join(name);
            std::fs::write(&f, text).unwrap();
            let mut last = String::new();
            for _ in 0..5 {
                match super::complete(&f.display().to_string(), text, row, col) {
                    Ok(c) if !c.items.is_empty() => return c.items,
                    Ok(_) => last = "an empty list".into(),
                    Err(e) => last = e,
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
            }
            vec![format!("nothing; last: {last}")]
        };
        // One unfinished line per file: the server reads the lines around
        // the cursor, and a stray `backg` above turns `$pr` into a selector.
        let head = "$primary: #336;\n@mixin card { padding: 1rem; }\n.a {\n";
        let props = ask("a.scss", &format!("{head}  backg\n}}\n"), 3, 7);
        let vars = ask("b.scss", &format!("{head}  color: $pr\n}}\n"), 3, 12);
        let mix = ask("c.scss", &format!("{head}  @inc\n}}\n"), 3, 6);
        let vals = ask("d.scss", &format!("{head}  display: \n}}\n"), 3, 11);
        let css = ask("plain.css", ".b { justify-c }\n", 0, 14);
        let _ = std::fs::remove_dir_all(&d);
        assert!(props.iter().any(|i| i.starts_with("background-color")), "{props:?}");
        assert!(vars.iter().any(|i| i == "$primary"), "{vars:?}");
        assert!(mix.iter().any(|i| i.starts_with("@include")), "{mix:?}");
        assert!(vals.iter().any(|i| i == "flex") && vals.iter().any(|i| i == "grid"), "{vals:?}");
        assert!(css.iter().any(|i| i.starts_with("justify-content")), "{css:?}");
    }

    #[test]
    fn a_path_is_a_file_uri() {
        assert_eq!(super::uri(std::path::Path::new("/home/a b/src/main.rs")), "file:///home/a%20b/src/main.rs");
    }
}

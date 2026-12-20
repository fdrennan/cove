//! A turn on any coding agent that speaks the Agent Client Protocol
//! (project/agents.rs has the table): Codex, Gemini CLI, OpenCode, Qwen
//! Code, GitHub Copilot, Cline, Goose, Claude Code. Cove is the client: it
//! starts the agent in the project, opens or reloads the thread's session,
//! sends the prompt, answers the agent's permission questions by the turn's
//! mode, and writes what happens as lines of its own into the turn's stream,
//! which `events` reads back for the thread like Claude's, Codex's and
//! OpenCode's (operator, 2026-12-20: "alternatives to claude code ... has to
//! be integrated well into cove threads").
//!
//! The turn runs detached like the others (localagent.rs run_in): a shell line
//! puts the agent in place if it is missing, then runs `cove acp-turn
//! <spec.json>`, this file's `cli`, with stderr into the turn's .err and its
//! exit status into .done. Stop ends its process group, agent and all.
//!
//! Stream lines, one JSON object each, `"type":"acp"`:
//!   {"kind":"session","id":S}     the agent's session, to resume next turn
//!   {"kind":"text","text":T}      one whole message from the agent
//!   {"kind":"tool","text":T}      a tool call, "read · note.txt"
//!   {"kind":"error","text":T}     something the person must know
//!   {"kind":"end","stop":R}       the turn's end and why (ACP stopReason)

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::mpsc::Receiver;

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::project::agents::{self, Agent};

/// Where Cove installs agents from npm, per person: `<this>/bin` is added to
/// the turn's PATH.
pub fn prefix() -> PathBuf {
    PathBuf::from(crate::host::home()).join(".local/share/cove/acp")
}

/// An ACP agent can be tried here: Cove can install the npm ones wherever the
/// stack (and its Node.js) is, and any already on PATH runs as it is.
pub fn usable() -> bool {
    crate::host::use_sh().is_some() || prefix().join("bin").is_dir()
}

/// What one turn needs, written beside it as `<id>.acp.json`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Spec {
    /// The picker id: `acp:gemini`, `acp:opencode/<model>`.
    pub model: String,
    pub dir: String,
    #[serde(default)]
    pub mode: Option<String>,
    /// The agent's session from the thread's last turn on it.
    #[serde(default)]
    pub resume: Option<String>,
    pub prompt: PathBuf,
    pub stream: PathBuf,
}

/// The shell line for one turn: the agent put in place when missing (its
/// stack module loaded, or its npm package installed into `prefix`), then
/// this binary's `acp-turn`.
pub fn script(spec_file: &Path, spec: &Spec, err: &Path, done: &Path) -> Result<String, String> {
    let (agent, _) = agents::parse(&spec.model).ok_or_else(|| format!("{}: not an agent Cove knows", spec.model))?;
    let me = std::env::current_exe().map_err(|e| format!("where Cove is: {e}"))?;
    let q = |s: &str| crate::api::shell_quote(s);
    let p = |p: &Path| q(&p.display().to_string());
    let bin = prefix().join("bin");
    let stack = crate::host::use_sh().map(|u| format!(". {} >/dev/null 2>&1; ", p(&u))).unwrap_or_default();
    // Node.js from the stack for npm agents (their programs are node scripts),
    // the agent's own module for one the stack carries.
    let mut load = Vec::new();
    if !agent.npm.is_empty() {
        load.push("command -v node >/dev/null 2>&1 || ml nodejs >/dev/null 2>&1".to_owned());
    }
    if !agent.module.is_empty() {
        load.push(format!("command -v {prog} >/dev/null 2>&1 || ml {m} >/dev/null 2>&1", prog = q(agent.argv[0]), m = q(agent.module)));
    }
    let say = |text: &str| format!("printf '%s\\n' {} >> {}", q(&json!({ "type": "acp", "kind": "tool", "text": text }).to_string()), p(&spec.stream));
    let install = if agent.npm.is_empty() {
        String::new()
    } else if crate::host::saved_settings().airgap {
        format!("command -v {prog} >/dev/null 2>&1 || {{ echo 'airgap mode: Cove does not download {name}' >&2; exit 3; }}; ", prog = q(agent.argv[0]), name = agent.name)
    } else {
        format!(
            "command -v {prog} >/dev/null 2>&1 || {{ {say}; npm install -g --prefix {prefix} --no-fund --no-audit {pkg} >&2 || exit 3; }}; ",
            prog = q(agent.argv[0]),
            say = say(&format!("installing {} for this account (first use; a minute or two)", agent.name)),
            prefix = p(&prefix()),
            pkg = q(agent.npm),
        )
    };
    Ok(format!(
        "cd {dir} || exit 1; export PATH={bin}:\"$PATH\"; {stack}{load}; {install}{me} acp-turn {spec} 2>> {err}; echo $? > {done}",
        dir = q(&spec.dir),
        bin = p(&bin),
        load = if load.is_empty() { ":".to_owned() } else { load.join("; ") },
        me = p(&me),
        spec = p(spec_file),
        err = p(err),
        done = p(done),
    ))
}

/// `cove acp-turn <spec.json>`: run the turn; 0 when the agent ended it.
pub fn cli(args: &[String]) -> i32 {
    let Some(file) = args.first() else {
        eprintln!("usage: cove acp-turn <spec.json>");
        return 2;
    };
    let spec: Spec = match std::fs::read_to_string(file).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("{file}: {e}");
            return 2;
        }
    };
    let mut out = match std::fs::OpenOptions::new().create(true).append(true).open(&spec.stream) {
        Ok(f) => f,
        Err(e) => {
            eprintln!("{}: {e}", spec.stream.display());
            return 2;
        }
    };
    match turn(&spec, &mut out) {
        Ok(code) => code,
        Err(e) => {
            line(&mut out, json!({ "kind": "error", "text": e }));
            1
        }
    }
}

fn line(out: &mut impl Write, mut v: Value) {
    v["type"] = json!("acp");
    let _ = writeln!(out, "{v}");
    let _ = out.flush();
}

/// The agent process and the conversation with it.
struct Client<'a, W: Write> {
    child: Child,
    stdin: ChildStdin,
    rx: Receiver<Value>,
    next: u64,
    out: &'a mut W,
    mode: Option<String>,
    dir: String,
    /// A session being reloaded replays its history: not written again.
    quiet: bool,
    text: String,
    /// Each tool call as heard so far, its updates merged over its start
    /// (Claude's adapter names the file only in the first, OpenCode only in
    /// a later one), and whether its line is written.
    tools: HashMap<String, (Value, bool)>,
}

impl<W: Write> Client<'_, W> {
    fn send(&mut self, v: Value) -> Result<(), String> {
        writeln!(self.stdin, "{v}").and_then(|_| self.stdin.flush()).map_err(|e| format!("the agent stopped listening: {e}"))
    }

    /// Ask, and handle what the agent says and asks meanwhile, until its answer.
    fn ask(&mut self, method: &str, params: Value) -> Result<Result<Value, Value>, String> {
        self.next += 1;
        let id = self.next;
        self.send(json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params }))?;
        loop {
            let v = self.rx.recv().map_err(|_| "the agent ended before it answered".to_owned())?;
            if v.get("method").is_some() {
                self.heard(&v)?;
            } else if v["id"].as_u64() == Some(id) {
                return Ok(match v.get("error") {
                    Some(e) => Err(e.clone()),
                    None => Ok(v["result"].clone()),
                });
            }
        }
    }

    /// A notification or a request from the agent.
    fn heard(&mut self, v: &Value) -> Result<(), String> {
        let method = v["method"].as_str().unwrap_or("");
        let Some(id) = v.get("id").cloned() else {
            if method == "session/update" && !self.quiet {
                self.update(&v["params"]["update"]);
            }
            return Ok(());
        };
        let result = match method {
            "session/request_permission" => json!({ "outcome": self.permission(&v["params"]) }),
            // Cove offers the agent no file or terminal of its own: it works
            // in the project with its own tools.
            _ => return self.send(json!({ "jsonrpc": "2.0", "id": id, "error": { "code": -32601, "message": format!("{method}: not offered by Cove") } })),
        };
        self.send(json!({ "jsonrpc": "2.0", "id": id, "result": result }))
    }

    fn flush_text(&mut self) {
        let t = std::mem::take(&mut self.text);
        if !t.trim().is_empty() {
            line(self.out, json!({ "kind": "text", "text": t.trim() }));
        }
    }

    fn update(&mut self, u: &Value) {
        match u["sessionUpdate"].as_str().unwrap_or("") {
            "agent_message_chunk" => {
                if let Some(t) = u["content"]["text"].as_str() {
                    self.text.push_str(t);
                }
            }
            "tool_call" | "tool_call_update" => {
                self.flush_text();
                let id = u["toolCallId"].as_str().unwrap_or("").to_owned();
                let (seen, said) = self.tools.entry(id).or_insert((json!({}), false));
                if let (Some(seen), Some(now)) = (seen.as_object_mut(), u.as_object()) {
                    now.iter().filter(|(_, v)| !v.is_null()).for_each(|(k, v)| {
                        seen.insert(k.clone(), v.clone());
                    });
                }
                let status = u["status"].as_str().unwrap_or("");
                let (what, named) = tool_words(seen, &self.dir);
                // Said once, when it says what it works on or when it is over;
                // a failure is said even after.
                if !*said && (named || matches!(status, "completed" | "failed")) {
                    *said = true;
                    line(self.out, json!({ "kind": "tool", "text": if status == "failed" { format!("{what} - failed") } else { what } }));
                } else if status == "failed" {
                    line(self.out, json!({ "kind": "tool", "text": format!("{what} - failed") }));
                }
            }
            "plan" => {
                self.flush_text();
                let steps: Vec<&str> = u["entries"].as_array().into_iter().flatten().filter_map(|e| e["content"].as_str()).collect();
                if !steps.is_empty() {
                    line(self.out, json!({ "kind": "tool", "text": format!("plan · {}", steps.join(" · ")) }));
                }
            }
            _ => {}
        }
    }

    /// What the agent asked to do, answered by the turn's mode.
    fn permission(&mut self, p: &Value) -> Value {
        let kind = p["toolCall"]["kind"].as_str().unwrap_or("other");
        let ok = agents::allows(self.mode.as_deref(), kind);
        let wanted: &[&str] = if ok { &["allow_always", "allow_once"] } else { &["reject_once", "reject_always"] };
        let options = p["options"].as_array().cloned().unwrap_or_default();
        let pick = wanted.iter().find_map(|w| options.iter().find(|o| o["kind"] == *w));
        if !ok {
            self.flush_text();
            let mode = crate::project::modes::MODES.iter().find(|(m, _, _)| Some(*m) == self.mode.as_deref()).map_or("this", |(_, l, _)| *l);
            line(self.out, json!({ "kind": "tool", "text": format!("refused in {mode} mode · {}", tool_words(&p["toolCall"], &self.dir).0) }));
        }
        match pick {
            Some(o) => json!({ "outcome": "selected", "optionId": o["optionId"] }),
            None => json!({ "outcome": "cancelled" }),
        }
    }
}

/// "read · note.txt", "execute · cargo test": a tool call in a few words.
fn tool_words(t: &Value, dir: &str) -> (String, bool) {
    let name = ["title", "kind"].iter().find_map(|k| t[*k].as_str().filter(|s| !s.is_empty())).unwrap_or("tool");
    let raw = &t["rawInput"];
    let what = ["command", "description", "path", "file_path", "filePath", "pattern", "query", "url"]
        .iter()
        .find_map(|k| raw[*k].as_str().map(str::to_owned).or_else(|| raw[*k].as_array().map(|a| a.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(" "))))
        .or_else(|| t["locations"][0]["path"].as_str().map(str::to_owned))
        .unwrap_or_default();
    let what = what.strip_prefix(&format!("{}/", dir.trim_end_matches('/'))).map(str::to_owned).unwrap_or(what);
    let what: String = what.lines().next().unwrap_or("").chars().take(160).collect();
    let what = what.trim();
    if what.is_empty() {
        (name.to_owned(), false)
    } else if name.contains(what) {
        // A title that already names it: "Read note.txt".
        (name.to_owned(), true)
    } else {
        (format!("{name} · {what}"), true)
    }
}

/// An error from the agent, in words.
fn said(e: &Value) -> String {
    let m = e["message"].as_str().unwrap_or("the agent refused");
    match e["data"].as_str().or_else(|| e["data"]["message"].as_str()) {
        Some(d) if !d.is_empty() && d != m => format!("{m}: {d}"),
        _ => m.to_owned(),
    }
}

/// The agent is up but still loading: ask again shortly.
fn not_ready(e: &Value) -> bool {
    e["data"]["errorName"] == "CatalogNotReady" || said(e).contains("No models are available")
}

fn needs_sign_in(e: &Value) -> bool {
    let m = said(e).to_ascii_lowercase();
    m.contains("auth") || m.contains("api key") || m.contains("sign in") || m.contains("log in") || m.contains("login")
}

/// A key this account already has for one of the agent's sign-ins: OpenAI's
/// for Codex and Qwen, Google's for Gemini (secrets.rs puts them in the env).
fn key_method(methods: &[Value]) -> Option<String> {
    let have = |v: &str| std::env::var(v).is_ok_and(|k| !k.trim().is_empty());
    methods.iter().find_map(|m| {
        let id = m["id"].as_str()?;
        let provider = m["_meta"]["api-key"]["provider"].as_str().unwrap_or(id);
        let ok = match provider {
            "openai" => have("OPENAI_API_KEY") || have("CODEX_API_KEY"),
            "google" | "gemini-api-key" => have("GEMINI_API_KEY") || have("GOOGLE_API_KEY"),
            _ => false,
        };
        ok.then(|| id.to_owned())
    })
}

fn turn(spec: &Spec, out: &mut impl Write) -> Result<i32, String> {
    let (agent, model) = agents::parse(&spec.model).ok_or_else(|| format!("{}: not an agent Cove knows", spec.model))?;
    let prompt = std::fs::read_to_string(&spec.prompt).map_err(|e| format!("{}: {e}", spec.prompt.display()))?;
    let mut child = Command::new(agent.argv[0])
        .args(&agent.argv[1..])
        .current_dir(&spec.dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::inherit())
        .spawn()
        .map_err(|e| format!("could not start {} ({}): {e} - {}", agent.name, agent.argv.join(" "), agent.sign_in))?;
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        for l in BufReader::new(stdout).lines().map_while(Result::ok) {
            // An agent's own log line on stdout is not the protocol: skipped.
            if let Ok(v) = serde_json::from_str::<Value>(&l) {
                if tx.send(v).is_err() {
                    break;
                }
            }
        }
    });
    let mut c = Client { child, stdin, rx, next: 0, out, mode: spec.mode.clone(), dir: spec.dir.clone(), quiet: false, text: String::new(), tools: HashMap::new() };
    let code = converse(&mut c, agent, model, spec, &prompt);
    c.flush_text();
    let _ = c.child.kill();
    let _ = c.child.wait();
    code
}

fn converse<W: Write>(c: &mut Client<W>, agent: &Agent, model: Option<&str>, spec: &Spec, prompt: &str) -> Result<i32, String> {
    let init = c
        .ask(
            "initialize",
            json!({
                "protocolVersion": 1,
                "clientCapabilities": { "fs": { "readTextFile": false, "writeTextFile": false }, "terminal": false },
                "clientInfo": { "name": "cove", "title": "Cove", "version": env!("CARGO_PKG_VERSION") }
            }),
        )?
        .map_err(|e| format!("{} did not start the protocol: {}", agent.name, said(&e)))?;
    let methods = init["authMethods"].as_array().cloned().unwrap_or_default();
    let can_load = init["agentCapabilities"]["loadSession"].as_bool() == Some(true);
    let new = json!({ "cwd": spec.dir, "mcpServers": [] });
    // The thread's session when the agent can reload it; else a new one (the
    // thread's handoff, written into the prompt, carries what was said).
    let mut opened = None;
    if let Some(sid) = spec.resume.as_deref().filter(|_| can_load) {
        c.quiet = true;
        let r = c.ask("session/load", json!({ "sessionId": sid, "cwd": spec.dir, "mcpServers": [] }))?;
        c.quiet = false;
        if let Ok(r) = r {
            opened = Some((sid.to_owned(), r));
        }
    }
    let (sid, session) = match opened {
        Some(o) => o,
        None => {
            let mut r = c.ask("session/new", new.clone())?;
            // Still loading its models (OpenCode's "CatalogNotReady", measured
            // 2026-12-20: the first session asked for failed one start in two):
            // asked again, every 2 s for up to 20 s.
            for _ in 0..10 {
                match &r {
                    Err(e) if not_ready(e) => {
                        std::thread::sleep(std::time::Duration::from_secs(2));
                        r = c.ask("session/new", new.clone())?;
                    }
                    _ => break,
                }
            }
            // Not signed in, with a key here that one of its sign-ins takes:
            // signed in with it, once.
            if let Err(e) = &r {
                if needs_sign_in(e) {
                    if let Some(m) = key_method(&methods) {
                        if c.ask("authenticate", json!({ "methodId": m }))?.is_ok() {
                            r = c.ask("session/new", new)?;
                        }
                    }
                }
            }
            match r {
                Ok(r) => (r["sessionId"].as_str().unwrap_or("").to_owned(), r),
                Err(e) if needs_sign_in(&e) => {
                    let theirs: Vec<&str> = methods.iter().filter_map(|m| m["description"].as_str().or_else(|| m["name"].as_str())).collect();
                    let how = if theirs.is_empty() { agent.sign_in.to_owned() } else { format!("{} ({})", agent.sign_in, theirs.join("; ")) };
                    return Err(format!("{} is not signed in for this account: {how}. Then send again.", agent.name));
                }
                Err(e) => return Err(format!("{} could not open a session: {}", agent.name, said(&e))),
            }
        }
    };
    if sid.is_empty() {
        return Err(format!("{} opened no session", agent.name));
    }
    line(c.out, json!({ "kind": "session", "id": sid }));
    settle(c, &sid, &session, model, agent)?;
    let text = format!("{}\n\n{prompt}", crate::project::modes::brief(c.mode.as_deref()));
    let r = c.ask("session/prompt", json!({ "sessionId": sid, "prompt": [{ "type": "text", "text": text }] }))?;
    c.flush_text();
    match r {
        Ok(r) => {
            let stop = r["stopReason"].as_str().unwrap_or("end_turn").to_owned();
            line(c.out, json!({ "kind": "end", "stop": stop }));
            Ok(if stop == "end_turn" { 0 } else { 1 })
        }
        Err(e) => Err(format!("{}: {}", agent.name, said(&e))),
    }
}

/// The session's mode and model as the turn asks: the agent's own setting
/// for Cove's mode (its permission questions are answered by the mode too),
/// and the model picked with it, when it offers one by that name.
fn settle<W: Write>(c: &mut Client<W>, sid: &str, session: &Value, model: Option<&str>, agent: &Agent) -> Result<(), String> {
    let options = session["configOptions"].as_array().cloned().unwrap_or_default();
    let values = |id: &str| -> Vec<String> {
        options
            .iter()
            .filter(|o| o["id"] == id || o["category"] == id)
            .flat_map(|o| o["options"].as_array().cloned().unwrap_or_default())
            .filter_map(|v| v["value"].as_str().or_else(|| v["id"].as_str()).map(str::to_owned))
            .collect()
    };
    let config_id = |id: &str| options.iter().find(|o| o["id"] == id || o["category"] == id).and_then(|o| o["id"].as_str()).map(str::to_owned);
    let wanted = agents::mode_wanted(c.mode.as_deref());
    let modes = values("mode");
    if let (Some(cid), Some(v)) = (config_id("mode"), wanted.iter().find(|w| modes.iter().any(|m| m == *w))) {
        let _ = c.ask("session/set_config_option", json!({ "sessionId": sid, "configId": cid, "value": v }))?;
    } else if let Some(v) = session["modes"]["availableModes"].as_array().and_then(|a| wanted.iter().find(|w| a.iter().any(|m| m["id"] == **w))) {
        let _ = c.ask("session/set_mode", json!({ "sessionId": sid, "modeId": v }))?;
    }
    if let Some(m) = model {
        match config_id("model") {
            Some(cid) if values("model").iter().any(|v| v == m) => {
                if let Err(e) = c.ask("session/set_config_option", json!({ "sessionId": sid, "configId": cid, "value": m }))? {
                    line(c.out, json!({ "kind": "error", "text": format!("{} kept its own model: {}", agent.name, said(&e)) }));
                }
            }
            _ => line(c.out, json!({ "kind": "error", "text": format!("{} offers no model {m} here; it answers on its own default", agent.name) })),
        }
    }
    Ok(())
}

/// One stream line as the thread's marks, or false when it is not ours.
pub fn events(v: &Value, out: &mut Vec<crate::api::AgentEvent>) -> bool {
    if v["type"] != "acp" {
        return false;
    }
    let ev = |kind: &str, text: String| crate::api::AgentEvent { kind: kind.into(), text };
    let text = v["text"].as_str().unwrap_or("").to_owned();
    match v["kind"].as_str() {
        Some(k @ ("text" | "tool" | "error")) if !text.is_empty() => out.push(ev(k, text)),
        Some("end") => match v["stop"].as_str().unwrap_or("end_turn") {
            "end_turn" => {}
            "max_tokens" => out.push(ev("error", "the agent ran out of room for its answer (its token limit)".into())),
            "max_turn_requests" => out.push(ev("error", "the agent stopped at its limit of steps for one turn".into())),
            "refusal" => out.push(ev("error", "the agent refused this request".into())),
            "cancelled" => out.push(ev("error", "the turn was stopped".into())),
            r => out.push(ev("error", format!("the agent stopped: {r}"))),
        },
        _ => {}
    }
    true
}

/// The agent's session a finished turn ran in.
pub fn session_of(stream: &str) -> Option<String> {
    stream.lines().find_map(|l| {
        let v: Value = serde_json::from_str(l).ok()?;
        (v["type"] == "acp" && v["kind"] == "session").then(|| v["id"].as_str().map(str::to_owned)).flatten()
    })
}

/// The turn said something final: it ended, or failed in words.
pub fn answered(stream: &str) -> bool {
    stream.lines().any(|l| l.contains("\"type\":\"acp\"") && (l.contains("\"kind\":\"end\"") || l.contains("\"kind\":\"error\"")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stream_reads_back_as_the_thread() {
        let s = [
            r#"{"type":"acp","kind":"session","id":"ses_1"}"#,
            r#"{"type":"acp","kind":"tool","text":"read · note.txt"}"#,
            r#"{"type":"acp","kind":"text","text":"heron"}"#,
            r#"{"type":"acp","kind":"end","stop":"end_turn"}"#,
        ]
        .join("\n");
        let mut out = Vec::new();
        for l in s.lines() {
            assert!(events(&serde_json::from_str(l).unwrap(), &mut out));
        }
        assert_eq!(out.iter().map(|e| (e.kind.as_str(), e.text.as_str())).collect::<Vec<_>>(), [("tool", "read · note.txt"), ("text", "heron")]);
        assert_eq!(session_of(&s).as_deref(), Some("ses_1"));
        assert!(answered(&s));
        let mut out = Vec::new();
        events(&json!({ "type": "acp", "kind": "end", "stop": "max_tokens" }), &mut out);
        assert_eq!(out[0].kind, "error");
        assert!(!events(&json!({ "type": "assistant" }), &mut out), "Claude's lines are not ours");
    }

    #[test]
    fn a_tool_call_in_a_few_words() {
        // OpenCode's, as measured 2026-12-20: the file only in the update.
        let u = json!({ "title": "read", "kind": "read", "locations": [{ "path": "/p/proj/note.txt" }], "rawInput": { "path": "note.txt" } });
        assert_eq!(tool_words(&u, "/p/proj"), ("read · note.txt".into(), true));
        let u = json!({ "title": "read", "kind": "read", "locations": [{ "path": "/p/proj/src/a.rs" }], "rawInput": {} });
        assert_eq!(tool_words(&u, "/p/proj/"), ("read · src/a.rs".into(), true));
        assert_eq!(tool_words(&json!({ "kind": "execute", "rawInput": { "command": ["cargo", "test"] } }), "/p"), ("execute · cargo test".into(), true));
        assert_eq!(tool_words(&json!({ "title": "Thinking" }), "/p"), ("Thinking".into(), false));
        // Claude's adapter: the title names the file, so it is said as it is.
        assert_eq!(tool_words(&json!({ "title": "Read note.txt", "kind": "read", "locations": [{ "path": "/p/note.txt" }] }), "/p"), ("Read note.txt".into(), true));
    }

    /// A real turn: OpenCode over ACP on the deployment's model server reads
    /// a file and answers, then the next turn reloads its session. Run with
    /// `opencode` on PATH and OPENCODE_CONFIG_CONTENT naming a model:
    /// `cargo test -- --ignored acp::tests::a_real_turn`.
    #[test]
    #[ignore]
    fn a_real_turn_over_acp() {
        let dir = std::env::temp_dir().join(format!("cove-acp-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("note.txt"), "secret word: heron\n").unwrap();
        // Any agent this account is signed in to: COVE_ACP_LIVE=acp:claude.
        let model = std::env::var("COVE_ACP_LIVE").unwrap_or_else(|_| "acp:opencode".into());
        let ask = |words: &str, resume: Option<String>, n: u32| {
            let prompt = dir.join(format!("p{n}"));
            std::fs::write(&prompt, words).unwrap();
            let spec = Spec { model: model.clone(), dir: dir.display().to_string(), mode: Some("ask".into()), resume, prompt, stream: dir.join(format!("s{n}")) };
            let mut out = std::fs::OpenOptions::new().create(true).append(true).open(&spec.stream).unwrap();
            let code = turn(&spec, &mut out).unwrap();
            (code, std::fs::read_to_string(&spec.stream).unwrap())
        };
        let (code, s) = ask("Read note.txt in this folder and reply with only the secret word in it.", None, 1);
        assert_eq!(code, 0, "{s}");
        let mut ev = Vec::new();
        s.lines().for_each(|l| {
            events(&serde_json::from_str(l).unwrap(), &mut ev);
        });
        assert!(ev.iter().any(|e| e.kind == "tool" && e.text.contains("note.txt")), "{s}");
        assert!(ev.iter().any(|e| e.kind == "text" && e.text.to_lowercase().contains("heron")), "{s}");
        let sid = session_of(&s).expect("a session");
        // The same session, reloaded: it remembers without reading again.
        let (code, s2) = ask("What was the secret word you found? Reply with only that word.", Some(sid.clone()), 2);
        assert_eq!(code, 0, "{s2}");
        assert_eq!(session_of(&s2).as_deref(), Some(sid.as_str()), "reloaded, not new");
        assert!(s2.to_lowercase().contains("heron"), "{s2}");
        assert!(!s2.contains("Read note.txt"), "the reloaded history is not written again: {s2}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_missing_sign_in_is_recognised() {
        assert!(needs_sign_in(&json!({ "code": -32000, "message": "Authentication required" })));
        assert!(needs_sign_in(&json!({ "code": -32000, "message": "Gemini API key is missing or not configured." })));
        assert!(!needs_sign_in(&json!({ "code": -32603, "message": "Internal error" })));
    }
}

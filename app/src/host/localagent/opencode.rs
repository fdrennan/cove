//! The agent on OpenCode, for models on the deployment's own model server
//! (models.rs; operator, 2026-12-04: "need the claude like interface though
//! dont want to rely on claude/anthropic for all agent communication").
//! OpenCode is the open-source coding agent (MIT): `opencode run --format
//! json` takes the turn, edits files and runs commands, and writes one JSON
//! object a line. Its provider is the model server alone, through the OpenAI
//! API every such server speaks, so a turn needs nothing of Anthropic's or
//! OpenAI's.
//!
//! A turn lives in the same files as a Claude or Codex one (localagent.rs:
//! runs/<id>.prompt .stream .err .done .pid .agent), and host.rs agent_events
//! reads its lines beside theirs, so the Agents tab, Stop and the thread do
//! not know which agent ran. A thread carries on in OpenCode's own session
//! (`--session <sessionID>`).
//!
//! Where it comes from: `opencode` on PATH, else the stack's module (`ml
//! OpenCode`, through envs::prefix, whichever stack this computer has).
//! Nothing here names a server, a model or a path of ndexr's.

use std::path::Path;

/// One turn's inputs (localagent.rs run_in).
pub struct Turn<'a> {
    pub dir: &'a str,
    /// The model server's name for the model (models::id).
    pub model: &'a str,
    pub mode: Option<&'a str>,
    pub resume: Option<&'a str>,
    pub prompt: &'a Path,
    pub stream: &'a Path,
    pub err: &'a Path,
    pub done: &'a Path,
}

/// The stack module OpenCode comes from where it is not on PATH.
const MODULE: &str = "OpenCode";

/// OpenCode's provider name for the model server, in `--model cove/<id>`.
const PROVIDER: &str = "cove";

fn on_path() -> bool {
    crate::host::runner::capture_within("command -v opencode", std::time::Duration::from_secs(5)).is_some_and(|p| p.trim().starts_with('/'))
}

/// The shell prefix that brings `opencode`: nothing when it is on PATH, the
/// stack's module load otherwise.
fn bring() -> Result<String, String> {
    if on_path() {
        return Ok(String::new());
    }
    // The stack's own words ("could not load module OpenCode through
    // /opt/ndexr/stack/use.sh") reached the thread as a 500 (2026-12-06):
    // say which program is missing and what it is for.
    crate::host::envs::prefix(MODULE).map_err(|e| format!("{} ({e})", missing()))
}

fn missing() -> String {
    "the local models run on OpenCode, and this computer's stack does not have it yet: once the stack publishes OpenCode (ml OpenCode) they work, or pick a Claude or Codex model meanwhile".into()
}

/// It can run here: a model server is set, and OpenCode is on PATH or its
/// module loads. A non-empty `bring()` is not enough: envs::prefix falls back
/// to the bare load line when resolving fails, and that line then failed at
/// run time with a 500 (2026-12-06), so the module must actually resolve.
pub fn usable() -> bool {
    super::models::url().is_some() && (on_path() || crate::host::envs::resolve(MODULE).is_ok())
}

pub fn why_not() -> String {
    if super::models::url().is_none() {
        return "no model server is set for this Cove: set COVE_MODELS_URL for the server, or a model server in Settings".into();
    }
    missing()
}

pub fn script(t: &Turn) -> Result<String, String> {
    Ok(script_with(&bring()?, t))
}

fn script_with(bring: &str, t: &Turn) -> String {
    let q = |s: &str| crate::api::shell_quote(s);
    let p = |p: &Path| q(&p.display().to_string());
    let resume = t.resume.map(|s| format!(" --session {}", q(s))).unwrap_or_default();
    // Plan and Ask read and answer: OpenCode's own read-only agent.
    let agent = if matches!(t.mode, Some("plan" | "ask")) { " --agent plan" } else { "" };
    // A SMALL MODEL SAYS IT WILL ACT AND STOPS (2026-12-07). gemma-4-e4b and
    // qwen3.5-9b ended turns on "I am running this search now." with no tool
    // call, and the thread showed it as an answer. When the last step stopped
    // on such a line, not a question, the turn carries on in the same session,
    // twice at most, with a note in the thread saying so.
    // ...OR HANDS THE PERSON THE WORK (2026-12-08). On Auto, gemma-4-e4b
    // answered "convert this app to a map" with `cat > src/App.ts << 'EOF'`
    // for the person to paste, and after a carry-on with `rm src/Meter.ts` in
    // a bash block. On Auto and Supervised the model does the work itself, so
    // a last answer that gives commands to run carries on the same way.
    let doing = !matches!(t.mode, Some("plan" | "ask"));
    let handed = if doing { handed_check(&p(t.stream)) } else { "false".into() };
    let hands = if t.mode == Some("supervised") {
        "Do not give me commands or code to paste. Make those changes yourself now with your write and edit tools, then tell me what you changed. A command you cannot run in this mode, name in one line. If you have already done it, say so in one line."
    } else {
        "Do not give me commands or code to paste. Run them and make the edits yourself now with your shell, write and edit tools, then tell me what you changed. If you have already done it, say so in one line."
    };
    format!(
        "{bring}cd {dir} || exit 1; opencode run --standalone --auto --format json --model {model}{agent}{resume} \"$(cat {prompt})\" < /dev/null > {stream} 2> {err}; rc=$?; \
         n=0; while [ $rc -eq 0 ] && [ $n -lt 2 ]; do \
           if {stalled}; then why='said what it would do next and stopped without doing it, so Cove asked it to carry on'; say={nudge}; \
           elif {handed}; then why='gave you commands to run instead of doing the work itself, so Cove asked it to do it'; say={hands}; \
           else break; fi; n=$((n+1)); \
           sid=$(grep -o '\"sessionID\":\"[^\"]*\"' {stream} | head -n 1 | cut -d'\"' -f4); [ -n \"$sid\" ] || break; \
           printf '{{\"type\":\"text\",\"sessionID\":\"%s\",\"part\":{{\"type\":\"text\",\"text\":\"Cove: the model %s (%s of 2).\"}}}}\\n' \"$sid\" \"$why\" \"$n\" >> {stream}; \
           opencode run --standalone --auto --format json --model {model}{agent} --session \"$sid\" \"$say\" < /dev/null >> {stream} 2>> {err}; rc=$?; done; \
         echo $rc > {done}",
        dir = q(t.dir),
        model = q(&format!("{PROVIDER}/{}", t.model)),
        prompt = p(t.prompt),
        stream = p(t.stream),
        err = p(t.err),
        done = p(t.done),
        stalled = stalled_check(&p(t.stream)),
        nudge = q("Carry on: do what you just said you would, now, with your tools. If you need something from me first, ask me in one question."),
        hands = q(hands),
    )
}

/// Shell test, true when the stream's last step stopped (no tool calls) on
/// a text that announces an action and does not ask the person anything.
fn stalled_check(stream: &str) -> String {
    format!(
        "tail -n 3 {stream} | grep -q '\"reason\":\"stop\"' \
         && last=$(grep '\"type\":\"text\"' {stream} | tail -n 1) \
         && ! printf '%s' \"$last\" | grep -qE '\\?[^a-zA-Z]*\"[,}}]' \
         && printf '%s' \"$last\" | grep -qiE \"{INTENT}\""
    )
}

/// Shell test, true when the stream's last step stopped on a text that gives
/// the person commands to run or a file to paste (HANDED).
fn handed_check(stream: &str) -> String {
    format!(
        "tail -n 3 {stream} | grep -q '\"reason\":\"stop\"' \
         && grep '\"type\":\"text\"' {stream} | tail -n 1 | grep -qE {}",
        crate::api::shell_quote(HANDED)
    )
}

/// What a reply that hands the work over looks like: a shell block, a
/// heredoc or a redirect that writes a file.
const HANDED: &str = "```(bash|sh|shell|zsh|console)|cat >|tee |<< *.?EOF";

/// The words a model uses when it announces a step instead of taking it.
const INTENT: &str = "(I will|I.ll|I am going to|I am now|I.m now|let me|next,? I) (now |immediately |first |then )?(run|search|start|execute|read|look|check|proceed|begin|create|write|edit|grep|list|scan|map|open|use|call|find|inspect|go)|I am (now )?(running|searching|starting|executing|reading|checking|scanning|listing|mapping)";

/// The turn's environment: OpenCode's whole configuration in
/// OPENCODE_CONFIG_CONTENT - the model server as its one provider, the mode's
/// permissions - and nothing fetched from the internet on its own account
/// (no model catalogue, no update), so it works on an airgapped server too.
/// `rules` is the turn's copy of `rules(mode)`, which OpenCode reads as
/// instructions beside the project's own AGENTS.md.
pub fn env(model: &str, mode: Option<&str>, rules: &Path) -> Result<Vec<(String, String)>, String> {
    let url = super::models::url().ok_or_else(why_not)?;
    let mut config = config(&url, super::models::key().as_deref(), model, mode);
    config["instructions"] = serde_json::json!([rules.display().to_string()]);
    Ok(vec![
        ("OPENCODE_CONFIG_CONTENT".into(), config.to_string()),
        ("OPENCODE_DISABLE_AUTOUPDATE".into(), "1".into()),
        ("OPENCODE_DISABLE_MODELS_FETCH".into(), "1".into()),
        ("OPENCODE_DISABLE_FREE_MODELS".into(), "1".into()),
        // Its own idea of Claude Code's files (CLAUDE.md, skills) stays out:
        // the project's AGENTS.md is what a non-Claude agent reads.
        ("OPENCODE_DISABLE_CLAUDE_CODE".into(), "1".into()),
    ])
}

/// How a model works in Cove, by mode: OpenCode's own prompt is written for
/// a person at a terminal who copies what it prints, and a small model
/// followed it on Auto by printing `cat > src/App.ts << 'EOF'` instead of
/// writing the file (2026-12-08). These are the same promises the modes make
/// for Claude, said to the model.
pub fn rules(mode: Option<&str>) -> String {
    let doing = match mode {
        Some("plan" | "ask") => "\
- This turn is read-only: you can read files, search the code, search the web and open web pages, and you cannot change files or run commands.
- Answer the question, or give a plan: which files change, and what changes in each, in words or as the new code for that file. Never as shell commands, heredocs or `cat >` lines for the person to run.
- When the person switches to Auto, you make the changes yourself.",
        Some("supervised") => "\
- Make every change yourself with your write and edit tools. You cannot run commands in this mode.
- Never put a command, a heredoc (`cat > file << 'EOF'`) or a whole file in your reply for the person to run or paste: write the file.
- If a command must run (an install, a test), name it in one line at the end and say why.",
        _ => "\
- Make every change yourself: write and edit files with your write and edit tools, and run commands with your shell tool.
- Never put a command, a heredoc (`cat > file << 'EOF'`) or a whole file in your reply for the person to run or paste. Code in your reply is only ever code you have already written to its file.",
    };
    format!(
        "# Working in Cove\n\n\
         You are the agent in Cove, working in the person's project folder beside them. They see your replies and the files you change, not a terminal.\n\n\
         {doing}\n\
         - Call your tools directly (read, write, edit, glob, grep, websearch, webfetch, and the shell where allowed). Do not wrap them in the `execute` code tool.\n\
         - Finish the task in this turn. Never end on what you will do next: do it.\n\
         - When you are done, say in a few lines what you changed and how you checked it.\n\
         - Ask only when you cannot go on without an answer, as one short question at the end of your reply.\n"
    )
}

fn config(url: &str, key: Option<&str>, model: &str, mode: Option<&str>) -> serde_json::Value {
    // The modes mean what they mean for Claude: Auto and Presenting do the
    // work (bypassPermissions), Supervised edits and runs no command
    // (acceptEdits), Plan and Ask change nothing (plan). Everything else -
    // web search, web pages, files outside the project, .env - is allowed,
    // as it is for Claude. A permission left at OpenCode's "ask" is one a run
    // cannot answer: `opencode run` rejected it and the model stopped with
    // "Cancelled a request for input this run cannot answer: Web Search"
    // (2026-12-08). `--auto` in the script approves what is not denied here;
    // "question" is denied so the model asks in its answer, where it is seen.
    let permission = match mode {
        Some("plan" | "ask") => serde_json::json!({ "*": "allow", "edit": "deny", "bash": "deny", "question": "deny" }),
        Some("supervised") => serde_json::json!({ "*": "allow", "bash": "deny", "question": "deny" }),
        _ => serde_json::json!({ "*": "allow", "question": "deny" }),
    };
    serde_json::json!({
        "$schema": "https://opencode.ai/config.json",
        "autoupdate": false,
        "share": "disabled",
        "model": format!("{PROVIDER}/{model}"),
        "small_model": format!("{PROVIDER}/{model}"),
        "permission": permission,
        // Web search asks once which service to use ("Allow OpenCode to
        // search the web?"), and a run cannot answer, so every search was
        // cancelled. Exa's hosted search takes no key.
        "websearch": { "provider": "exa" },
        "provider": {
            PROVIDER: {
                "npm": "@ai-sdk/openai-compatible",
                "name": "Your model server",
                "options": { "baseURL": format!("{url}/v1"), "apiKey": key.unwrap_or("none") },
                "models": { model: { "name": model } }
            }
        }
    })
}

/// The OpenCode session a turn ran in: every line carries it.
pub fn session_of(stream: &str) -> Option<String> {
    stream.lines().find_map(|l| serde_json::from_str::<serde_json::Value>(l).ok()?["sessionID"].as_str().map(str::to_owned))
}

/// The turn said something final: a step finished, or it failed.
/// The run reached its last step or said why not. A step that ends in tool
/// calls (`"reason":"tool-calls"`) is mid-turn: a run that died after one has
/// not answered, and its stderr is the reason shown (OpenCode 2.4.4, measured
/// 2026-12-05 on llama-server).
pub fn answered(stream: &str) -> bool {
    stream.lines().any(|l| (l.contains("\"type\":\"step_finish\"") && l.contains("\"reason\":\"stop\"")) || l.contains("\"type\":\"error\""))
}

/// One line of an OpenCode stream as the Agents tab's marks, or false when
/// the line is not OpenCode's (it always carries a sessionID).
pub fn events(v: &serde_json::Value, out: &mut Vec<crate::api::AgentEvent>) -> bool {
    if v["sessionID"].as_str().is_none() {
        return false;
    }
    let ev = |kind: &str, text: String| crate::api::AgentEvent { kind: kind.into(), text };
    let line = |s: &str| -> String { s.lines().next().unwrap_or("").chars().take(160).collect() };
    let part = &v["part"];
    match v["type"].as_str() {
        Some("text") => {
            let t = part["text"].as_str().unwrap_or("").trim();
            if !t.is_empty() {
                out.push(ev("text", t.to_owned()));
            }
        }
        Some("tool_use") => {
            let name = part["tool"].as_str().unwrap_or("tool");
            let i = &part["state"]["input"];
            let what = ["description", "command", "filePath", "file_path", "pattern", "path", "url", "query"].iter().find_map(|k| i[*k].as_str()).unwrap_or("");
            let what = line(what);
            out.push(ev("tool", if what.trim().is_empty() { name.to_owned() } else { format!("{name} · {what}") }));
        }
        Some("error") => {
            let e = &v["error"];
            let msg = e["data"]["message"].as_str().or_else(|| e["message"].as_str()).or_else(|| e["name"].as_str()).unwrap_or("the run failed");
            out.push(ev("error", line(msg)));
        }
        _ => {}
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_names_only_the_given_server() {
        let c = config("http://10.0.0.5:8090", None, "qwen", Some("supervised"));
        assert_eq!(c["model"], "cove/qwen");
        assert_eq!(c["provider"]["cove"]["options"]["baseURL"], "http://10.0.0.5:8090/v1");
        assert_eq!(c["permission"]["bash"], "deny");
        assert_eq!(c["permission"]["*"], "allow");
        assert!(c["permission"].get("edit").is_none(), "supervised edits");
    }

    #[test]
    fn plan_changes_nothing() {
        let c = config("http://h", Some("k"), "m", Some("plan"));
        assert_eq!(c["permission"]["edit"], "deny");
        assert_eq!(c["permission"]["bash"], "deny");
        assert_eq!(c["provider"]["cove"]["options"]["apiKey"], "k");
    }

    #[test]
    fn auto_does_the_work_and_plan_never_hands_over_commands() {
        let auto = rules(None);
        assert!(auto.contains("Make every change yourself") && auto.contains("shell tool"), "{auto}");
        assert!(rules(Some("supervised")).contains("cannot run commands"));
        let plan = rules(Some("plan"));
        assert!(plan.contains("read-only") && plan.contains("Never as shell commands"), "{plan}");
        for m in [None, Some("supervised"), Some("plan")] {
            assert!(rules(m).contains("Never end on what you will do next"));
        }
    }

    #[test]
    fn every_mode_allows_what_claude_allows_and_asks_nothing() {
        for mode in [None, Some("supervised"), Some("plan"), Some("ask"), Some("presenting")] {
            let c = config("http://h", None, "m", mode);
            let p = c["permission"].as_object().unwrap();
            assert_eq!(p["*"], "allow", "{mode:?}");
            assert!(p.values().all(|v| v != "ask"), "{mode:?}: a run cannot answer an ask");
            assert!(p.get("websearch").is_none() && p.get("webfetch").is_none(), "{mode:?}: the web stays readable");
        }
        assert_eq!(config("http://h", None, "m", None)["permission"].as_object().unwrap().len(), 2);
        assert_eq!(config("http://h", None, "m", Some("plan"))["websearch"]["provider"], "exa", "no first-search question");
    }

    #[test]
    fn a_turn_that_announces_and_stops_is_stalled_and_others_are_not() {
        let dir = std::env::temp_dir().join(format!("opencode-stall-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let f = dir.join("s");
        let run = |text: &str, reason: &str| -> bool {
            let t = serde_json::json!({"type": "text", "sessionID": "ses_1", "part": {"type": "text", "text": text, "time": {"end": 1}}});
            let e = serde_json::json!({"type": "step_finish", "sessionID": "ses_1", "part": {"type": "step-finish", "reason": reason}});
            std::fs::write(&f, format!("{t}\n{e}\n")).unwrap();
            let sh = stalled_check(&crate::api::shell_quote(&f.display().to_string()));
            std::process::Command::new("sh").args(["-c", &sh]).status().unwrap().success()
        };
        // Measured 2026-12-07, gemma-4-e4b and qwen3.5-9b:
        assert!(run("I will now search all R files in src/r/ for every box::use(...) statement.\n\nI am running this search now.", "stop"));
        assert!(run("To overcome this I will change tactics. I will start by listing the relevant files.", "stop"));
        assert!(!run("Do you approve this comprehensive, staged plan?", "stop"), "a question waits for the person");
        assert!(!run("app_file() is used in 12 places: src/r/app.r:37, ...", "stop"), "an answer is an answer");
        assert!(!run("I will now search.", "tool-calls"), "mid-turn is not stalled");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_stalled_turn_carries_on_in_its_session_with_a_note() {
        let dir = std::env::temp_dir().join(format!("opencode-loop-{}", std::process::id()));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        // A stand-in opencode: the first run announces and stops, a resumed one answers.
        std::fs::write(bin.join("opencode"), "#!/bin/sh\ncase \"$*\" in *--session*) echo \"$*\" > \"$OC_ARGS\"; t='Found 12 calls.';; *) t='I am running this search now.';; esac\n\
            printf '{\"type\":\"text\",\"sessionID\":\"ses_7\",\"part\":{\"type\":\"text\",\"text\":\"%s\"}}\\n{\"type\":\"step_finish\",\"sessionID\":\"ses_7\",\"part\":{\"type\":\"step-finish\",\"reason\":\"stop\"}}\\n' \"$t\"\n").unwrap();
        std::process::Command::new("chmod").args(["+x", &bin.join("opencode").display().to_string()]).status().unwrap();
        let (pr, st, er, dn) = (dir.join("p"), dir.join("s"), dir.join("e"), dir.join("d"));
        std::fs::write(&pr, "map it").unwrap();
        let d = dir.display().to_string();
        let t = Turn { dir: &d, model: "m", mode: Some("plan"), resume: None, prompt: &pr, stream: &st, err: &er, done: &dn };
        let sh = script_with("", &t);
        let ok = std::process::Command::new("sh").args(["-c", &sh])
            .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()))
            .env("OC_ARGS", dir.join("args")).status().unwrap().success();
        assert!(ok);
        let s = std::fs::read_to_string(&st).unwrap();
        assert!(s.contains("Cove: the model said what it would do next"), "{s}");
        assert!(s.contains("Found 12 calls."), "carried on once and answered: {s}");
        assert_eq!(s.matches("Cove: the model").count(), 1, "stops nudging once it answers");
        let args = std::fs::read_to_string(dir.join("args")).unwrap();
        assert!(args.contains("--session ses_7") && args.contains("--agent plan"), "{args}");
        assert!(args.contains("--standalone --auto"), "its own server and config, nothing left to ask: {args}");
        assert_eq!(std::fs::read_to_string(&dn).unwrap().trim(), "0");
        // Every line still parses for the Agents tab.
        assert!(s.lines().all(|l| serde_json::from_str::<serde_json::Value>(l).is_ok()), "{s}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// Runs the turn script against a stand-in opencode whose first run says
    /// `first` and whose resumed run answers "Wrote src/App.ts.".
    fn run_stand_in(tag: &str, first: &str, mode: Option<&str>) -> String {
        let dir = std::env::temp_dir().join(format!("opencode-{tag}-{}", std::process::id()));
        let bin = dir.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(dir.join("first"), first).unwrap();
        std::fs::write(bin.join("opencode"), "#!/bin/sh\ncase \"$*\" in *--session*) t='Wrote src/App.ts.';; *) t=$(cat \"$OC_FIRST\");; esac\n\
            printf '{\"type\":\"text\",\"sessionID\":\"ses_8\",\"part\":{\"type\":\"text\",\"text\":\"%s\"}}\\n{\"type\":\"step_finish\",\"sessionID\":\"ses_8\",\"part\":{\"type\":\"step-finish\",\"reason\":\"stop\"}}\\n' \"$t\"\n").unwrap();
        std::process::Command::new("chmod").args(["+x", &bin.join("opencode").display().to_string()]).status().unwrap();
        let (pr, st, er, dn) = (dir.join("p"), dir.join("s"), dir.join("e"), dir.join("d"));
        std::fs::write(&pr, "make it a map").unwrap();
        let d = dir.display().to_string();
        let t = Turn { dir: &d, model: "m", mode, resume: None, prompt: &pr, stream: &st, err: &er, done: &dn };
        assert!(std::process::Command::new("sh").args(["-c", &script_with("", &t)])
            .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()))
            .env("OC_FIRST", dir.join("first")).status().unwrap().success());
        let s = std::fs::read_to_string(&st).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        s
    }

    #[test]
    fn on_auto_a_reply_that_hands_over_commands_carries_on() {
        // The 2026-12-08 reply, as it sits in the stream: JSON-escaped newlines.
        let handed = r"I will overwrite src/App.ts.\n\n```bash\ncat > src/App.ts << 'EOF'\nimport x\nEOF\n```";
        let s = run_stand_in("auto", handed, None);
        assert!(s.contains("Cove: the model gave you commands to run instead of doing the work itself"), "{s}");
        assert!(s.contains("Wrote src/App.ts."), "{s}");
        assert_eq!(s.matches("Cove: the model").count(), 1, "{s}");
        // Plan cannot change files, so a plan written as code is its answer.
        let s = run_stand_in("plan", handed, Some("plan"));
        assert!(!s.contains("Cove: the model"), "{s}");
        // An ordinary answer is left alone.
        let s = run_stand_in("done", "Wrote src/App.ts and checked it builds.", None);
        assert!(!s.contains("Cove: the model"), "{s}");
    }

    #[test]
    fn only_the_last_step_is_an_answer() {
        let mid = r#"{"type":"step_finish","sessionID":"ses_1","part":{"type":"step-finish","reason":"tool-calls"}}"#;
        let end = r#"{"type":"step_finish","sessionID":"ses_1","part":{"type":"step-finish","reason":"stop"}}"#;
        assert!(!answered(mid));
        assert!(answered(&format!("{mid}\n{end}\n")));
        assert!(answered(r#"{"type":"error","sessionID":"ses_1","error":{"name":"APIError"}}"#));
    }

    #[test]
    fn events_read_opencode_lines_only() {
        let mut out = Vec::new();
        assert!(!events(&serde_json::json!({"type": "assistant"}), &mut out));
        assert!(events(&serde_json::json!({"type": "text", "sessionID": "ses_1", "part": {"text": "hi"}}), &mut out));
        assert!(events(&serde_json::json!({"type": "tool_use", "sessionID": "ses_1", "part": {"tool": "bash", "state": {"input": {"command": "ls -la\nmore"}}}}), &mut out));
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].text, "bash · ls -la");
        assert_eq!(session_of("{\"type\":\"step_start\",\"sessionID\":\"ses_9\"}\n").as_deref(), Some("ses_9"));
    }
}

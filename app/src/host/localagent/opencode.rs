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
    /// The turn's `look` command (write_look), when this computer has a
    /// headless browser: Cove opens the app with it after the changes, and
    /// the model may too.
    pub look: Option<&'a Path>,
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
    // ...AND SAYS "DONE" OVER A BROKEN APP (2026-12-08). gemma-4-e4b deleted
    // src/Meter.ts and src/Log.ts, rewrote src/App.ts, never built, and called
    // the conversion complete over a blank page. On Auto and Supervised, a
    // turn that changed files is built (.cove/build.sh) and, for an app on a
    // port, restarted and asked for its health URL; a failure goes back to the
    // model with the error, in the same session, under the same limit of two.
    // ...OR OVER A PAGE THAT DOES NOT SHOW WHAT WAS ASKED (2026-12-08). qwen's
    // "Himalaya map" built, answered, showed its title and had no browser
    // error - and no map. A machine cannot tell that; the model can, from the
    // screenshot (models read images since the same day). So when the check
    // passes, Cove opens the page (`look`) and gives the model what it shows
    // beside the request, to fix what is missing or say what it saw.
    let stamp = p(&t.done.with_extension("stamp"));
    let look = t.look.map(|l| p(l)).unwrap_or_default();
    let on_path = t.look.and_then(|l| l.parent()).map(|b| format!("export PATH={}:\"$PATH\"; ", p(b))).unwrap_or_default();
    format!(
        "{bring}{on_path}cd {dir} || exit 1; touch {stamp}; {check_fn} site; \
         opencode run --standalone --auto --format json --model {model}{agent}{resume} \"$(cat {prompt})\" < /dev/null > {stream} 2> {err}; rc=$?; \
         sid=$(grep -o '\"sessionID\":\"[^\"]*\"' {stream} | head -n 1 | cut -d'\"' -f4); \
         note() {{ printf '{{\"type\":\"text\",\"sessionID\":\"%s\",\"part\":{{\"type\":\"text\",\"text\":\"Cove: %s\"}}}}\\n' \"$sid\" \"$1\" >> {stream}; }}; \
         ok=; n=0; while [ $rc -eq 0 ] && [ -n \"$sid\" ]; do why=; seen=; \
           if {doing} && {changed}; then check; c=$?; if [ $c -eq 0 ]; then ok=1; \
             if [ -n \"$seen\" ]; then why='opened the app and asked the model whether the page shows what was asked'; \
               say=$(printf 'Cove built the app and opened it in a browser. This is what the live page shows:\\n\\n%s\\n\\nOpen the screenshot with your read tool and look at it. Compare it with what I asked for:\\n\\n%s\\n\\nIf anything I asked for is missing or wrong on the page, fix it now, then look again with: %s\\n\\nIf it is all there, say so in one line and name what you saw.' \"$seen\" \"$(head -c 1200 {prompt})\" \"$again\"); fi; \
             elif [ $c -eq 1 ]; then ok=0; \
             why='the app failed its build or check after the changes, so Cove gave the model the error'; \
             say=$(printf 'Cove built and checked the app after your changes, and it failed:\\n\\n%s\\n\\nFix this now with your tools. Then run .cove/build.sh yourself until it passes.%s' \"$fail\" \"${{again:+ Then see the page with: $again}}\"); fi; fi; \
           if [ -z \"$why\" ]; then \
             if {stalled}; then why='the model said what it would do next and stopped without doing it, so Cove asked it to carry on'; say={nudge}; \
             elif {handed}; then why='the model gave you commands to run instead of doing the work itself, so Cove asked it to do it'; say={hands}; fi; fi; \
           [ -n \"$why\" ] || break; \
           if [ $n -ge 3 ]; then [ \"$ok\" = 0 ] && note 'the app still fails its build or check after three tries: the error is in .cove/run/build.log or .cove/run/app.log.'; break; fi; \
           n=$((n+1)); note \"$why ($n of 3).\"; \
           opencode run --standalone --auto --format json --model {model}{agent} --session \"$sid\" \"$say\" < /dev/null >> {stream} 2>> {err}; rc=$?; done; \
         [ \"$ok\" = 1 ] && note 'built the app after the changes, and it passed its check.'; \
         echo $rc > {done}",
        dir = q(t.dir),
        model = q(&format!("{PROVIDER}/{}", t.model)),
        prompt = p(t.prompt),
        stream = p(t.stream),
        err = p(t.err),
        done = p(t.done),
        stamp = stamp,
        check_fn = check_fn(&stamp, &look),
        changed = changed_check(&stamp),
        doing = doing,
        stalled = stalled_check(&p(t.stream)),
        nudge = q("Carry on: do what you just said you would, now, with your tools. If you need something from me first, ask me in one question."),
        hands = q(hands),
    )
}

/// The browser `look` runs on: the stack's headless Chrome and node.
const LOOK_MODULES: &str = "chrome-headless-shell nodejs";

/// Writes the turn's `look` command as `<at>.bin/look` (its script and
/// screenshot beside `at`): a page opened in a headless browser, its text,
/// browser errors and a screenshot (opencode/look.mjs). Exits 2 where this
/// computer has no such browser. None when the stack cannot even be asked.
/// The turn puts `<at>.bin` on PATH, so the model types `look URL`: given the
/// full path, qwen3.5-9b ran it from the project folder instead (2026-12-08).
pub fn write_look(at: &Path) -> Option<std::path::PathBuf> {
    let bring = crate::host::envs::prefix(LOOK_MODULES).ok()?;
    let mjs = at.with_extension("mjs");
    std::fs::write(&mjs, include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/host/localagent/opencode/look.mjs"))).ok()?;
    let q = |p: &Path| crate::api::shell_quote(&p.display().to_string());
    let script = format!(
        "#!/usr/bin/env bash\n\
         # look URL [SCREENSHOT.png]: open a page in a headless browser and say what it shows.\n\
         if ! ( {bring}command -v chrome-headless-shell && command -v node ) > /dev/null 2>&1; then echo 'look: no headless browser on this computer'; exit 2; fi\n\
         {bring}exec node {mjs} \"$1\" \"${{2:-{png}}}\"\n",
        mjs = q(&mjs),
        png = at.with_extension("png").display(),
    );
    let bin = at.with_extension("bin");
    std::fs::create_dir_all(&bin).ok()?;
    let cmd = bin.join("look");
    std::fs::write(&cmd, script).ok()?;
    // Beside it, `tools`: Cove's toolchain manager (host/toolchain), so the
    // model formats, checks and tests with the same tools the editor uses
    // instead of guessing which formatter or linter this project has. A
    // release replaces the binary under a running server: /proc then names
    // the old one "(deleted)", and the new one sits at the same path.
    let cove = std::env::current_exe().ok()?.display().to_string().trim_end_matches(" (deleted)").to_owned();
    let tools = bin.join("tools");
    std::fs::write(&tools, format!("#!/usr/bin/env bash\n# tools format|check|test|which FILE-OR-DIR: format, diagnose or test with the stack's tools.\nexec {} tools \"$@\"\n", crate::api::shell_quote(&cove))).ok()?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for f in [&cmd, &tools] {
            std::fs::set_permissions(f, std::fs::Permissions::from_mode(0o755)).ok()?;
        }
    }
    Some(cmd)
}

/// Shell test, true when a file the person would call theirs changed since
/// `stamp` (what builds write, the app's logs and git are left out).
fn changed_check(stamp: &str) -> String {
    format!("[ -n \"$(find . -newer {stamp} -type f {SKIP} 2>/dev/null | head -n 1)\" ]")
}

/// `find` tests that leave out what builds write, the app's logs and git.
const SKIP: &str = "-not -path './.git/*' -not -path './.cove/run/*' -not -path '*/node_modules/*' -not -path './static/js/*' -not -path './target/*' -not -path './supporting_docs/*'";

/// Shell functions `site` and `check`. `site` reads .cove/app.env for where
/// the app is seen: an app on a port at its loopback address, a Shiny module
/// at https://<its folder's name>/ - served by the platform, which hot-reloads
/// it, so there is nothing to restart - through this computer's nginx when
/// that serves the name (LOOK_RESOLVE, exported so the model's own `look` uses
/// it too). `check` builds the project, restarts an app on a port and waits
/// for its health URL, and opens the page with `look`. On failure `$fail`
/// holds what to tell the model; on a pass `$seen` holds what the page shows.
/// A project with no .cove/build.sh returns 2: nothing to check. `look` exits
/// 2 where there is no browser or the page needs a sign-in, and is skipped.
/// app.env is read only when it exists: in sh (dash), `.` on a missing file
/// ends the whole script, and `site` runs in every project, Plan included.
fn check_fn(stamp: &str, look: &str) -> String {
    let skip = SKIP;
    format!(
        "site() {{ APP_KIND=; APP_PORT=; APP_HEALTH=; url=; again=; [ -f .cove/app.env ] && . ./.cove/app.env; \
           if [ \"$APP_KIND\" = port ] && [ -n \"$APP_PORT\" ]; then url=\"http://127.0.0.1:$APP_PORT/\"; \
           elif [ \"$APP_KIND\" = module ]; then h=$(basename \"$PWD\"); case \"$h\" in *.*) url=\"https://$h/\"; \
             curl -sk -o /dev/null --max-time 5 --resolve \"$h:443:127.0.0.1\" \"$url\" && export LOOK_RESOLVE=\"MAP $h 127.0.0.1\";; esac; fi; \
           [ -n \"{look}\" ] && [ -n \"$url\" ] && again=\"look $url\"; return 0; }}; \
         check() {{ errs=; tools=; [ -n \"{look}\" ] && tools=\"$(dirname {look})/tools\"; \
           if [ -n \"$tools\" ] && [ -x \"$tools\" ]; then for f in $(find . -newer {stamp} -type f {skip} 2>/dev/null | head -n 12); do \
             e=$(\"$tools\" check \"$f\" 2>&1); [ $? -eq 1 ] && errs=$(printf '%s\\n%s' \"$errs\" \"$(printf '%s\\n' \"$e\" | grep ': error:' | head -n 15)\"); done; fi; \
           touch {stamp}; if [ -n \"$errs\" ]; then fail=$(printf 'The language tools found errors in the files you changed:\\n%s' \"$errs\"); return 1; fi; \
           [ -x .cove/build.sh ] || return 2; site; \
           out=$(timeout 600 .cove/build.sh 2>&1) || {{ fail=$(printf '%s\\n' \"$out\" | tail -n 40); return 1; }}; \
           if [ \"$APP_KIND\" = port ] && [ -n \"$APP_PORT\" ] && [ -x .cove/up.sh ]; then \
             {{ [ -x .cove/down.sh ] && .cove/down.sh; .cove/up.sh; }} > /dev/null 2>&1 < /dev/null; i=0; \
             until curl -fsS -o /dev/null --max-time 5 \"http://127.0.0.1:$APP_PORT${{APP_HEALTH:-/}}\"; do i=$((i+1)); \
               if [ $i -ge 60 ]; then fail=$(printf 'The app did not answer on port %s within 60 s of a restart. The end of .cove/run/app.log:\\n%s' \"$APP_PORT\" \"$(tail -n 30 .cove/run/app.log 2>/dev/null)\"); return 1; fi; sleep 1; done; \
           fi; \
           if [ -n \"{look}\" ] && [ -n \"$url\" ]; then page=$({look} \"$url\" 2>&1); r=$?; \
             if [ $r -eq 1 ]; then fail=$(printf 'The app answers, but its page in a browser is broken:\\n%s' \"$page\"); return 1; fi; \
             [ $r -eq 0 ] && seen=$page; fi; \
           touch {stamp}; return 0; }};"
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
pub fn env(model: &str, mode: Option<&str>, rules: &Path, dir: &Path) -> Result<Vec<(String, String)>, String> {
    let url = super::models::url().ok_or_else(why_not)?;
    let mut config = config(&url, super::models::key().as_deref(), model, mode, super::models::context(&url, model));
    config["instructions"] = serde_json::json!(instructions(rules, dir));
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
pub fn rules(mode: Option<&str>, dir: &Path, look: Option<&Path>) -> String {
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
         {brief}\n\n\
         {doing}\n\
         - Call your tools directly (read, write, edit, glob, grep, websearch, webfetch, and the shell where allowed). Do not wrap them in the `execute` code tool.\n\
         - Finish the task in this turn. Never end on what you will do next: do it.\n\
         - When you are done, say in a few lines what you changed and how you checked it.\n\
         - Ask only when you cannot go on without an answer, as one short question at the end of your reply.\n\n\
         {project}\n\
         ## Tools on this computer\n\n\
         - Programs come from the software stack: load and use one in the same shell command (`ml R && Rscript x.R`). \"command not found\" means not loaded.\n\
         {tools}\
         - Icons and pictures, saved with where they came from: `ndexr-media icon \"<what>\"` (SVG icons from open sets), `ndexr-media generate \"<prompt>\" --name <file>`, `ndexr-media fetch <url> --licence \"<licence>\"`. Files go to images/. The site's own icon: `ndexr-media --dir .cove/site icon \"<subject>\"`, then set \"icon\" in .cove/site/site.json to the file it wrote.\n",
        project = project_brief(dir, look),
        brief = crate::project::modes::brief(mode),
        tools = if look.is_some() { "- Format, check and test with the project's own tools: `tools format FILE`, `tools check FILE` (errors as file:line:col), `tools test`. Run `tools check` on every file you change before you say you are done; Cove runs it after your turn too.\n" } else { "" },
    )
}

/// The project, as the model needs it before it starts: what it is, how it
/// builds and runs, and which docs to read. Read from .cove/app.env and the
/// folder, so it is true of this project; OpenCode reads no CLAUDE.md, and
/// a local model that was told none of this wrote Effect UI from memory
/// (2026-12-08).
fn project_brief(dir: &Path, look: Option<&Path>) -> String {
    let env = std::fs::read_to_string(dir.join(".cove/app.env")).unwrap_or_default();
    let get = |k: &str| env.lines().find_map(|l| l.trim().strip_prefix(&format!("{k}=")).map(|v| v.trim_matches('"').to_owned())).filter(|v| !v.is_empty());
    let mut b = format!("## This project\n\n- Folder: {}.", dir.display());
    if let Some(lang) = get("APP_LANGUAGE") {
        b.push_str(&format!(" A {lang} app."));
    }
    b.push('\n');
    if dir.join("CONTEXT.md").is_file() {
        b.push_str("- CONTEXT.md says what it is for: read it first.\n");
    }
    if dir.join(".cove/build.sh").is_file() {
        b.push_str("- Build it with `.cove/build.sh` (its output is kept in .cove/run/build.log). After your turn Cove builds it and checks the app, and gives you any error to fix.\n");
    }
    let host = dir.file_name().map(|n| n.to_string_lossy().into_owned()).filter(|h| h.contains('.'));
    let seen_at = match (get("APP_KIND").as_deref(), get("APP_PORT"), host) {
        (Some("port"), Some(port), _) => {
            let health = get("APP_HEALTH").unwrap_or_else(|| "/".into());
            b.push_str(&format!("- It runs at http://127.0.0.1:{port} (health: {health}). Restart it with `.cove/down.sh && .cove/up.sh`; its log is .cove/run/app.log.\n"));
            Some((format!("http://127.0.0.1:{port}/"), "build, restart, then run"))
        }
        (Some("module"), _, Some(host)) => {
            b.push_str(&format!("- It is a Shiny module (module.r) the platform serves at https://{host}/ and reloads on every save: there is nothing to start or restart. The build loads it as the platform does and renders its page.\n"));
            Some((format!("https://{host}/"), "save and build, then run"))
        }
        _ => None,
    };
    if let (Some((url, steps)), true) = (seen_at, look.is_some()) {
        b.push_str(&format!("- Check your work on the live page, never by assuming: {steps} `look {url}`. It opens the page in a browser and prints its text and any browser errors, and saves a screenshot: open the screenshot with your read tool and look at it. The job is done only when the page shows what was asked for.\n"));
    }
    let mut docs: Vec<String> = std::fs::read_dir(dir.join("docs")).into_iter().flatten().flatten()
        .filter_map(|e| e.file_name().into_string().ok()).filter(|n| n.ends_with(".md")).collect();
    docs.sort();
    if !docs.is_empty() {
        b.push_str(&format!("- Its docs: {}. Before you write code with a framework, read its doc here and use only the calls it shows; never write a framework's API from memory.\n", docs.iter().map(|d| format!("docs/{d}")).collect::<Vec<_>>().join(", ")));
    }
    b
}

/// What OpenCode reads as instructions: Cove's rules, then the project's own
/// AGENTS.md and CONTEXT.md. A CONTEXT.md past 24 KB stays a file to read:
/// a 9B model's context is 64k tokens and OpenCode's prompt is 13-20k.
fn instructions(rules: &Path, dir: &Path) -> Vec<String> {
    let mut v = vec![rules.display().to_string()];
    for name in ["AGENTS.md", "CONTEXT.md"] {
        let f = dir.join(name);
        if std::fs::metadata(&f).is_ok_and(|m| m.is_file() && m.len() <= 24 * 1024) {
            v.push(f.display().to_string());
        }
    }
    v
}

/// Tool rounds one `opencode run` may take before it must answer. qwen3.5-9b's
/// whole first pass on the Himalaya task (9 reads, 14 writes and edits, 10
/// shell commands, a web fetch) took 27 rounds and 34 tool calls (2026-12-08).
const STEPS: u32 = 60;

fn config(url: &str, key: Option<&str>, model: &str, mode: Option<&str>, window: Option<u64>) -> serde_json::Value {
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
    // The window the server gives the model, so OpenCode compacts the
    // session before a turn outgrows it instead of the server refusing it.
    // A quarter is kept for the answer, up to 16k tokens.
    let mut entry = serde_json::json!({ "name": model });
    if let Some(n) = window {
        entry["limit"] = serde_json::json!({ "context": n, "output": (n / 4).min(16384) });
    }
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
        // A small model that has lost the thread keeps calling tools: the
        // third pass of a 2026-12-08 qwen3.5-9b turn ran 30 minutes of curl
        // and grep without changing course. Each run ends in a written answer
        // after STEPS tool rounds; Cove's checks then decide what happens next.
        "agent": { "build": { "steps": STEPS }, "plan": { "steps": STEPS } },
        "provider": {
            PROVIDER: {
                "npm": "@ai-sdk/openai-compatible",
                "name": "Your model server",
                "options": { "baseURL": format!("{url}/v1"), "apiKey": key.unwrap_or("none") },
                "models": { model: entry }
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
        let c = config("http://10.0.0.5:8090", None, "qwen", Some("supervised"), None);
        assert_eq!(c["model"], "cove/qwen");
        assert_eq!(c["provider"]["cove"]["options"]["baseURL"], "http://10.0.0.5:8090/v1");
        assert_eq!(c["permission"]["bash"], "deny");
        assert_eq!(c["permission"]["*"], "allow");
        assert!(c["permission"].get("edit").is_none(), "supervised edits");
        assert_eq!(c["agent"]["build"]["steps"], STEPS, "a run cannot wander forever");
    }

    #[test]
    fn the_served_window_reaches_opencode() {
        let c = config("http://h", None, "qwen", None, Some(65536));
        assert_eq!(c["provider"]["cove"]["models"]["qwen"]["limit"]["context"], 65536);
        assert_eq!(c["provider"]["cove"]["models"]["qwen"]["limit"]["output"], 16384);
        assert!(config("http://h", None, "qwen", None, None)["provider"]["cove"]["models"]["qwen"].get("limit").is_none());
    }

    #[test]
    fn plan_changes_nothing() {
        let c = config("http://h", Some("k"), "m", Some("plan"), None);
        assert_eq!(c["permission"]["edit"], "deny");
        assert_eq!(c["permission"]["bash"], "deny");
        assert_eq!(c["provider"]["cove"]["options"]["apiKey"], "k");
    }

    #[test]
    fn auto_does_the_work_and_plan_never_hands_over_commands() {
        let none = Path::new("/nonexistent");
        let auto = rules(None, none, None);
        assert!(auto.contains("Make every change yourself") && auto.contains("shell tool"), "{auto}");
        assert!(rules(Some("supervised"), none, None).contains("cannot run commands"));
        let plan = rules(Some("plan"), none, None);
        assert!(plan.contains("read-only") && plan.contains("Never as shell commands"), "{plan}");
        for m in [None, Some("supervised"), Some("plan")] {
            assert!(rules(m, none, None).contains("Never end on what you will do next"));
        }
    }

    #[test]
    fn every_mode_allows_what_claude_allows_and_asks_nothing() {
        for mode in [None, Some("supervised"), Some("plan"), Some("ask"), Some("presenting")] {
            let c = config("http://h", None, "m", mode, None);
            let p = c["permission"].as_object().unwrap();
            assert_eq!(p["*"], "allow", "{mode:?}");
            assert!(p.values().all(|v| v != "ask"), "{mode:?}: a run cannot answer an ask");
            assert!(p.get("websearch").is_none() && p.get("webfetch").is_none(), "{mode:?}: the web stays readable");
        }
        assert_eq!(config("http://h", None, "m", None, None)["permission"].as_object().unwrap().len(), 2);
        assert_eq!(config("http://h", None, "m", Some("plan"), None)["websearch"]["provider"], "exa", "no first-search question");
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
        let t = Turn { dir: &d, model: "m", mode: Some("plan"), resume: None, prompt: &pr, stream: &st, err: &er, done: &dn, look: None };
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
        let t = Turn { dir: &d, model: "m", mode, resume: None, prompt: &pr, stream: &st, err: &er, done: &dn, look: None };
        assert!(std::process::Command::new("sh").args(["-c", &script_with("", &t)])
            .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()))
            .env("OC_FIRST", dir.join("first")).status().unwrap().success());
        let s = std::fs::read_to_string(&st).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        s
    }

    #[test]
    fn a_turn_that_breaks_the_build_gets_the_error_and_fixes_it() {
        let dir = std::env::temp_dir().join(format!("opencode-check-{}", std::process::id()));
        let (bin, proj) = (dir.join("bin"), dir.join("proj"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(proj.join(".cove")).unwrap();
        std::fs::create_dir_all(proj.join("src")).unwrap();
        // The build fails until the model has fixed it.
        std::fs::write(proj.join(".cove/build.sh"), "#!/bin/sh\n[ -f src/fixed ] || { echo 'load-check: static/js/App.js: boom'; exit 1; }\necho 'load-check: 4 modules load'\n").unwrap();
        std::fs::write(proj.join(".cove/app.env"), "APP_LANGUAGE=node\nAPP_KIND=module\n").unwrap();
        // A stand-in opencode: the first run edits App.ts and says done; the
        // resumed run, given the error, fixes it.
        std::fs::write(bin.join("opencode"), "#!/bin/sh\ncase \"$*\" in *--session*) echo \"$*\" > \"$OC_ARGS\"; touch src/fixed; t='Fixed.';; *) echo x > src/App.ts; t='Done.';; esac\n\
            printf '{\"type\":\"text\",\"sessionID\":\"ses_9\",\"part\":{\"type\":\"text\",\"text\":\"%s\"}}\\n{\"type\":\"step_finish\",\"sessionID\":\"ses_9\",\"part\":{\"type\":\"step-finish\",\"reason\":\"stop\"}}\\n' \"$t\"\n").unwrap();
        for f in [bin.join("opencode"), proj.join(".cove/build.sh")] {
            std::process::Command::new("chmod").args(["+x", &f.display().to_string()]).status().unwrap();
        }
        let (pr, st, er, dn) = (dir.join("p"), dir.join("s"), dir.join("e"), dir.join("d"));
        std::fs::write(&pr, "make it a map").unwrap();
        let d = proj.display().to_string();
        let t = Turn { dir: &d, model: "m", mode: None, resume: None, prompt: &pr, stream: &st, err: &er, done: &dn, look: None };
        assert!(std::process::Command::new("sh").args(["-c", &script_with("", &t)])
            .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()))
            .env("OC_ARGS", dir.join("args")).status().unwrap().success());
        let s = std::fs::read_to_string(&st).unwrap();
        assert!(s.contains("Cove: the app failed its build or check after the changes"), "{s}");
        assert!(s.contains("Fixed."), "{s}");
        assert!(s.contains("Cove: built the app after the changes, and it passed its check."), "{s}");
        let args = std::fs::read_to_string(dir.join("args")).unwrap();
        assert!(args.contains("load-check: static/js/App.js: boom"), "the model is given the error: {args}");
        assert!(s.lines().all(|l| serde_json::from_str::<serde_json::Value>(l).is_ok()), "{s}");
        // Plan changes nothing, so it is never built.
        let _ = std::fs::remove_file(proj.join("src/fixed"));
        let t = Turn { mode: Some("plan"), ..t };
        std::process::Command::new("sh").args(["-c", &script_with("", &t)])
            .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()))
            .env("OC_ARGS", dir.join("args")).status().unwrap();
        assert!(!std::fs::read_to_string(&st).unwrap().contains("Cove: "), "plan is not built");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn errors_the_language_tools_find_in_changed_files_go_back_to_the_model() {
        // No build script: before Cove's toolchain, a Python project's turn
        // was never checked at all.
        let dir = std::env::temp_dir().join(format!("opencode-tools-{}", std::process::id()));
        let (bin, proj) = (dir.join("bin"), dir.join("proj"));
        for d in [bin.clone(), proj.join("src")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(dir.join("look"), "#!/bin/sh\nexit 2\n").unwrap();
        // `tools check` as cove prints it: file:line:col: severity: message [code].
        std::fs::write(dir.join("tools"), "#!/bin/sh\nif grep -q '\"a\"' \"$2\"; then echo \"$2:2:16: error: Unsupported operand types for + (\\\"int\\\" and \\\"str\\\") [operator]\"; echo \"$2:1:1: warning: style\"; exit 1; fi; echo 'no problems'\n").unwrap();
        std::fs::write(bin.join("opencode"), "#!/bin/sh\ncase \"$*\" in *--session*) echo \"$*\" >> \"$OC_ARGS\"; printf 'def f(x: int) -> int:\\n    return x + 1\\n' > src/a.py; t='Fixed the type.';; *) printf 'def f(x: int) -> int:\\n    return x + \"a\"\\n' > src/a.py; t='Done.';; esac\n\
            printf '{\"type\":\"text\",\"sessionID\":\"ses_t\",\"part\":{\"type\":\"text\",\"text\":\"%s\"}}\\n{\"type\":\"step_finish\",\"sessionID\":\"ses_t\",\"part\":{\"type\":\"step-finish\",\"reason\":\"stop\"}}\\n' \"$t\"\n").unwrap();
        for f in [bin.join("opencode"), dir.join("look"), dir.join("tools")] {
            std::process::Command::new("chmod").args(["+x", &f.display().to_string()]).status().unwrap();
        }
        let (pr, st, er, dn) = (dir.join("p"), dir.join("s"), dir.join("e"), dir.join("d"));
        std::fs::write(&pr, "add f").unwrap();
        let (d, look) = (proj.display().to_string(), dir.join("look"));
        let t = Turn { dir: &d, model: "m", mode: None, resume: None, prompt: &pr, stream: &st, err: &er, done: &dn, look: Some(&look) };
        assert!(std::process::Command::new("sh").args(["-c", &script_with("", &t)])
            .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()))
            .env("OC_ARGS", dir.join("args")).status().unwrap().success());
        let s = std::fs::read_to_string(&st).unwrap();
        let args = std::fs::read_to_string(dir.join("args")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(s.contains("Cove: the app failed its build or check after the changes") && s.contains("Fixed the type."), "{s}");
        assert!(args.contains("src/a.py:2:16: error: Unsupported operand types"), "the model gets the error: {args}");
        assert!(!args.contains("warning: style"), "warnings are not sent back as failures: {args}");
        assert_eq!(s.matches("(1 of 3)").count(), 1, "fixed once, not asked again: {s}");
    }

    #[test]
    fn a_page_that_passes_is_shown_to_the_model_beside_the_request() {
        let dir = std::env::temp_dir().join(format!("opencode-look-{}", std::process::id()));
        let (bin, proj) = (dir.join("bin"), dir.join("proj"));
        for d in [bin.clone(), proj.join(".cove"), proj.join("src")] {
            std::fs::create_dir_all(d).unwrap();
        }
        let port = 20000 + (std::process::id() % 20000) as u16;
        std::fs::write(proj.join(".cove/app.env"), format!("APP_LANGUAGE=node\nAPP_KIND=port\nAPP_PORT={port}\nAPP_HEALTH=/\n")).unwrap();
        std::fs::write(proj.join(".cove/build.sh"), "#!/bin/sh\necho built\n").unwrap();
        std::fs::write(proj.join(".cove/up.sh"), "#!/bin/sh\n. ./.cove/app.env\nnohup python3 -m http.server \"$APP_PORT\" --bind 127.0.0.1 > /dev/null 2>&1 &\necho $! > .cove/pid\n").unwrap();
        std::fs::write(proj.join(".cove/down.sh"), "#!/bin/sh\n[ -f .cove/pid ] && kill \"$(cat .cove/pid)\" 2> /dev/null; sleep 0.3; exit 0\n").unwrap();
        // The page has its title and, until the model adds it, no map.
        std::fs::write(dir.join("look"), "#!/bin/sh\nif [ -f src/map ]; then echo 'Text on the page: Himalayas | a map with 5 peaks'; else echo 'Text on the page: Himalayas'; fi\nexit 0\n").unwrap();
        // The model: first it makes a page; shown it, adds the map; shown it again, confirms.
        std::fs::write(bin.join("opencode"), "#!/bin/sh\ncase \"$*\" in *--session*) echo \"$*\" >> \"$OC_ARGS\"; if [ -f src/map ]; then t='All there: the map with 5 peaks.'; else touch src/map; t='Added the map.'; fi;; *) echo x > src/App.ts; t='Done.';; esac\n\
            printf '{\"type\":\"text\",\"sessionID\":\"ses_l\",\"part\":{\"type\":\"text\",\"text\":\"%s\"}}\\n{\"type\":\"step_finish\",\"sessionID\":\"ses_l\",\"part\":{\"type\":\"step-finish\",\"reason\":\"stop\"}}\\n' \"$t\"\n").unwrap();
        for f in [bin.join("opencode"), dir.join("look"), proj.join(".cove/build.sh"), proj.join(".cove/up.sh"), proj.join(".cove/down.sh")] {
            std::process::Command::new("chmod").args(["+x", &f.display().to_string()]).status().unwrap();
        }
        let (pr, st, er, dn) = (dir.join("p"), dir.join("s"), dir.join("e"), dir.join("d"));
        std::fs::write(&pr, "make it a map of the himalayas").unwrap();
        let (d, look) = (proj.display().to_string(), dir.join("look"));
        let t = Turn { dir: &d, model: "m", mode: None, resume: None, prompt: &pr, stream: &st, err: &er, done: &dn, look: Some(&look) };
        let ran = std::process::Command::new("sh").args(["-c", &script_with("", &t)])
            .env("PATH", format!("{}:{}", bin.display(), std::env::var("PATH").unwrap_or_default()))
            .env("OC_ARGS", dir.join("args")).status().unwrap().success();
        let _ = std::process::Command::new("sh").args(["-c", ".cove/down.sh"]).current_dir(&proj).status();
        assert!(ran);
        let s = std::fs::read_to_string(&st).unwrap();
        let args = std::fs::read_to_string(dir.join("args")).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(s.contains("whether the page shows what was asked (1 of 3)") && s.contains("(2 of 3)"), "{s}");
        assert!(s.contains("Added the map.") && s.contains("All there: the map with 5 peaks."), "{s}");
        assert!(args.contains("Text on the page: Himalayas") && args.contains("make it a map of the himalayas"), "the model sees the page and the request: {args}");
        assert!(s.contains("Cove: built the app after the changes, and it passed its check."), "{s}");
        assert!(s.lines().all(|l| serde_json::from_str::<serde_json::Value>(l).is_ok()), "{s}");
    }

    #[test]
    fn the_brief_says_how_this_project_builds_runs_and_where_its_docs_are() {
        let dir = std::env::temp_dir().join(format!("opencode-brief-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".cove")).unwrap();
        std::fs::create_dir_all(dir.join("docs")).unwrap();
        std::fs::write(dir.join(".cove/app.env"), "APP_LANGUAGE=node\nAPP_KIND=port\nAPP_PORT=11034\nAPP_HEALTH=/health\n").unwrap();
        std::fs::write(dir.join(".cove/build.sh"), "").unwrap();
        std::fs::write(dir.join("docs/effect-ui.md"), "# x").unwrap();
        std::fs::write(dir.join("CONTEXT.md"), "# ctx").unwrap();
        let r = rules(None, &dir, Some(Path::new("/runs/1.bin/look")));
        assert!(r.contains("A node app."), "{r}");
        assert!(r.contains("`.cove/build.sh`") && r.contains("http://127.0.0.1:11034 (health: /health)"), "{r}");
        assert!(r.contains("docs/effect-ui.md") && r.contains("never write a framework's API from memory"), "{r}");
        assert!(r.contains("ndexr-media --dir .cove/site icon"), "{r}");
        assert!(r.contains("`look http://127.0.0.1:11034/`") && r.contains("done only when the page shows what was asked"), "{r}");
        let i = instructions(Path::new("/r.md"), &dir);
        assert_eq!(i.len(), 2, "rules and CONTEXT.md, no AGENTS.md here: {i:?}");
        let _ = std::fs::remove_dir_all(&dir);
        // A Shiny module is looked at where the platform serves it, by its folder's name.
        let m = std::env::temp_dir().join(format!("opencode-brief-{}/geyser.apps.example.org", std::process::id()));
        std::fs::create_dir_all(m.join(".cove")).unwrap();
        std::fs::write(m.join(".cove/app.env"), "APP_LANGUAGE=r\nAPP_KIND=module\n").unwrap();
        let r = rules(None, &m, Some(Path::new("/runs/1.bin/look")));
        assert!(r.contains("`look https://geyser.apps.example.org/`") && r.contains("nothing to start or restart"), "{r}");
        let _ = std::fs::remove_dir_all(m.parent().unwrap());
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

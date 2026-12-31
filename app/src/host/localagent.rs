//! The agent on this computer's own Claude (operator, 2026-11-15: "if a user
//! has claude locally and we can see it then use it, doesnt need to be forced
//! into using our services"). Signed out of ndexr, with `claude` installed and
//! signed in here, Cove's agent queries are answered on this computer:
//! `claude -p` in the project folder, its stream-json read by the same parser
//! the platform's runs use (host.rs agent_events), so the Agents tab does not
//! know the difference. Signed in, the platform answers as before.
//!
//! The files are the platform's layout, under ~/.local/state/cove/agent:
//!   runs/<id>.prompt .stream .err .done .pid   one turn
//!   threads/<domain>/<id>.prompt                which thread it belongs to
//! A turn resumes the claude session of the thread's last finished turn, so a
//! thread is one conversation, as on the platform.

/// Any agent that speaks the Agent Client Protocol (acp.rs,
/// project/agents.rs): Codex, Gemini CLI, OpenCode, Qwen Code, Copilot, ...
pub mod acp;
/// The agent on OpenAI's Codex, for the gpt-* models (codex.rs).
pub mod codex;
/// Models on the deployment's own model server (models.rs), run on OpenCode
/// (opencode.rs).
pub mod models;
pub mod opencode;
/// Messages waiting for the run going, and the helper that starts them
/// whether or not Cove is open (waiting.rs).
pub mod waiting;

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde_json::Value;

use crate::api::{AgentChunk, AgentEvent, AgentTurn, ClaudeView, Query};

fn root() -> PathBuf {
    PathBuf::from(crate::host::home()).join(".local/state/cove/agent")
}

fn runs() -> PathBuf {
    root().join("runs")
}

fn thread(domain: &str) -> PathBuf {
    root().join("threads").join(domain)
}

/// Where `claude` is: on the login shell's PATH, else where its installers
/// put it - the native installer's ~/.local/bin, the old local install, npm,
/// bun, volta, nvm, Homebrew. A person account Cove's server made often has
/// no ~/.profile, so ~/.local/bin was never on PATH: `claude` ran in the
/// Terminal (which adds it) while the agent said none was here (operator,
/// 2026-11-25, ndexrtesting.com: "should always work with whatever the
/// default claude installer is setup as").
pub fn claude_bin() -> Option<String> {
    if let Some(p) = crate::host::runner::capture_within("command -v claude", Duration::from_secs(5)).map(|p| p.trim().to_owned()).filter(|p| p.starts_with('/')) {
        return Some(p);
    }
    let home = PathBuf::from(crate::host::home());
    let mut places: Vec<PathBuf> = [".local/bin/claude", ".claude/local/claude", ".npm-global/bin/claude", ".bun/bin/claude", ".volta/bin/claude", ".local/share/pnpm/claude", "bin/claude"].iter().map(|r| home.join(r)).collect();
    if let Ok(dirs) = std::fs::read_dir(home.join(".nvm/versions/node")) {
        places.extend(dirs.flatten().map(|d| d.path().join("bin/claude")));
    }
    places.extend(["/usr/local/bin/claude", "/opt/homebrew/bin/claude", "/usr/bin/claude"].iter().map(PathBuf::from));
    places.into_iter().find(|p| is_program(p)).map(|p| p.display().to_string())
}

fn is_program(p: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
    }
    #[cfg(not(unix))]
    {
        p.is_file()
    }
}

/// `claude` found (claude_bin) and signed in here: its own credentials file,
/// an account in ~/.claude.json (a Mac keeps the token in the keychain), or
/// a token or key in the environment. A yes is kept 30 s (the Agents tab
/// polls); a no is asked again after 3 s, so installing Claude or signing in
/// shows at once.
static SEEN: Mutex<Option<(Instant, bool)>> = Mutex::new(None);

/// Ask again on the next look, after anything that changes the answer: a
/// connect, a forget, Claude Code installed. A connect that had just saved a
/// good token answered "not ready" from a 3 s old "no" (operator, 2026-11-27,
/// ndexrtesting.com: "we successfully connected claude but it says continue
/// without?").
fn forget_seen() {
    *SEEN.lock().unwrap() = None;
}

pub fn usable() -> bool {
    let mut seen = SEEN.lock().unwrap();
    if let Some((at, ok)) = *seen {
        if at.elapsed() < Duration::from_secs(if ok { 30 } else { 3 }) {
            return ok;
        }
    }
    let home = PathBuf::from(crate::host::home());
    let signed_in = home.join(".claude/.credentials.json").is_file()
        || std::fs::read_to_string(home.join(".claude.json")).is_ok_and(|t| t.contains("\"oauthAccount\""))
        || !crate::host::account::find_local_claude().is_empty()
        || saved_token().is_some()
        || crate::host::secrets::bedrock_model().is_some()
        || crate::host::secrets::holds("claude");
    let ok = signed_in && claude_bin().is_some();
    *seen = Some((Instant::now(), ok));
    ok
}

/// What stands between this server and an agent, in a sentence the person
/// can act on: no Claude here, or one that is not signed in.
pub fn why_not() -> String {
    let user = std::env::var("USER").unwrap_or_default();
    let who = if user.is_empty() { String::new() } else { format!(" for {user}") };
    match claude_bin() {
        None => format!("Connect your Claude to start. Claude Code is not installed{who} on this server - run its installer (curl -fsSL https://claude.ai/install.sh | bash) in the Terminal, then claude login. Or sign in to ndexr."),
        Some(_) => format!("Connect your Claude to start. Claude Code is here but not signed in{who}."),
    }
}

/// The agent's queries, answered here when nobody is signed in to ndexr and
/// this computer's Claude is ready; None leaves them to the usual way.
pub fn answer(q: &Query) -> Option<Result<Value, String>> {
    if crate::host::account::find_key().is_some() {
        return None;
    }
    answer_here(q)
}

/// The same for `cove serve`, asked by a browser with no ndexr sign-in: an
/// ndexr key saved on the server does not matter there - without the
/// person's own sign-in the platform cannot be asked as them anyway, and a
/// key left by the installer sent every agent turn to a 401.
pub fn answer_here(q: &Query) -> Option<Result<Value, String>> {
    let mine = matches!(q, Query::AgentRun { .. } | Query::AgentPoll { .. } | Query::AgentStop { .. } | Query::AgentHistory { .. } | Query::AgentThreads { .. } | Query::AgentQueue { .. } | Query::AgentBusy { .. } | Query::ClaudeStatus);
    // Claude or Codex: either one ready here is enough for the agent.
    if !mine || !(usable() || codex::usable() || opencode::usable() || acp::usable()) {
        return None;
    }
    let v = |r: Result<Value, String>| Some(r);
    match q {
        Query::AgentRun { model, .. } if !agent_usable(model) => v(Err(agent_why_not(model))),
        Query::AgentRun { domain, prompt, model, cwd, mode, fresh } => v(run(domain, prompt, model, cwd.as_deref(), mode.as_deref(), *fresh).map(Value::from)),
        Query::AgentPoll { id, offset } => v(poll(id, *offset).and_then(|c| serde_json::to_value(c).map_err(|e| e.to_string()))),
        Query::AgentStop { id } => v(stop(id).map(Value::from)),
        Query::AgentHistory { domain } => v(history(domain).and_then(|h| serde_json::to_value(h).map_err(|e| e.to_string()))),
        Query::AgentThreads { domain, op, id } => v(threads(domain, op, id).and_then(|h| serde_json::to_value(h).map_err(|e| e.to_string()))),
        Query::AgentQueue { domain, op, id, ask } => v(waiting::answer(domain, op, id, ask.clone()).and_then(|h| serde_json::to_value(h).map_err(|e| e.to_string()))),
        Query::AgentBusy { domains } => v(serde_json::to_value(busy(domains)).map_err(|e| e.to_string())),
        Query::ClaudeStatus => v(serde_json::to_value(status()).map_err(|e| e.to_string())),
        _ => None,
    }
}

/// A server of the person's own, with no ndexr platform (`cove serve` or
/// `cove multiuser` on, say, ndexrtesting.com): Claude is this server's
/// business alone (operator, 2026-11-27: "claude should be accessible
/// immediately on install, like cove should be able to set up and install
/// it"; "we show errors on the landing page for a new cove system"). Its
/// status, connect and forget are answered here; Claude Code is installed
/// for the person the first time anyone asks; and until it can run, the
/// agent's thread and busy marks are empty rather than errors - only a turn
/// says what is missing.
pub fn answer_own(q: &Query) -> Option<Result<Value, String>> {
    let j = |r: Result<ClaudeView, String>| Some(r.and_then(|v| serde_json::to_value(v).map_err(|e| e.to_string())));
    match q {
        Query::ClaudeStatus => j(Ok(own_status())),
        Query::ClaudeConnect { token } => j(connect(token)),
        Query::ClaudeForget => j(forget().map(|_| own_status())),
        Query::AgentHistory { .. } if !usable() && !codex::usable() && !opencode::usable() && !acp::usable() => Some(Ok(Value::Array(Vec::new()))),
        Query::AgentThreads { .. } if !usable() && !codex::usable() && !opencode::usable() && !acp::usable() => Some(serde_json::to_value(crate::api::ThreadsView::default()).map_err(|e| e.to_string())),
        Query::AgentQueue { op, .. } if op == "list" && !usable() && !codex::usable() && !opencode::usable() && !acp::usable() => Some(serde_json::to_value(crate::api::QueueView::default()).map_err(|e| e.to_string())),
        Query::AgentBusy { .. } if !usable() && !codex::usable() && !opencode::usable() && !acp::usable() => Some(Ok(Value::Object(Default::default()))),
        // A GPT model runs on OpenAI's Codex (codex.rs), a model on the
        // deployment's server on OpenCode (opencode.rs), anything else on Claude.
        Query::AgentRun { model, .. } if !agent_usable(model) => Some(Err(agent_why_not(model))),
        // Messages are ndexr's: a Cove on its own has none, and says nothing
        // about them - not an error on the first page a new server shows
        // (operator, 2026-11-27: "this cannot be seen on first login, this
        // means setup has failed").
        Query::Inbox { .. } => Some(serde_json::to_value(crate::api::InboxView::default()).map_err(|e| e.to_string())),
        Query::ProjectNames { .. } => Some(serde_json::to_value(crate::api::ProjectNames::default()).map_err(|e| e.to_string())),
        Query::InboxAct { .. } | Query::SendRequest { .. } | Query::Spoken { .. } | Query::ReadAloud { .. } => Some(Err(ON_ITS_OWN.into())),
        _ => answer_here(q),
    }
}

/// What a Cove with no ndexr behind it says of what only ndexr's servers do.
pub const ON_ITS_OWN: &str = "This Cove runs on its own, without ndexr's servers: messages, requests and spoken replies go through those servers, so they are not here.";

/// Where a key or token Cove was given is kept: in the person's home, 0600,
/// one `NAME=value` line, handed to every `claude` the agent starts.
fn token_file() -> PathBuf {
    PathBuf::from(crate::host::home()).join(".config/ndexr/claude.env")
}

/// The variable Claude Code reads a token or key from, by its prefix.
fn token_var(t: &str) -> Option<&'static str> {
    if t.starts_with("sk-ant-oat") {
        Some("CLAUDE_CODE_OAUTH_TOKEN")
    } else if t.starts_with("sk-ant-api") {
        Some("ANTHROPIC_API_KEY")
    } else {
        None
    }
}

pub(crate) fn saved_token() -> Option<(&'static str, String)> {
    let text = std::fs::read_to_string(token_file()).ok()?;
    let v = text.lines().find_map(|l| l.split_once('=').map(|(_, v)| v.trim().to_owned()))?;
    token_var(&v).map(|n| (n, v))
}

/// Claude Code, installed for this person by Anthropic's own installer
/// (into ~/.local/bin, where claude_bin looks), once per process and in the
/// background: the setup step shows it going and then asks only for the
/// sign-in. Not in airgap mode, which asks nothing of the network.
static INSTALL: Mutex<Option<Result<(), String>>> = Mutex::new(None);
static INSTALLING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

fn install_in_background() {
    if crate::host::saved_settings().airgap || INSTALL.lock().unwrap().is_some() || INSTALLING.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(|| {
        let out = crate::host::runner::capture_within("curl -fsSL https://claude.ai/install.sh | bash 2>&1; echo \"exit=$?\"", Duration::from_secs(600)).unwrap_or_default();
        let r = if claude_bin().is_some() {
            Ok(())
        } else {
            let tail: Vec<&str> = out.lines().rev().take(3).collect();
            Err(format!("Claude Code's installer did not finish: {}", tail.into_iter().rev().collect::<Vec<_>>().join(" / ")))
        };
        *INSTALL.lock().unwrap() = Some(r);
        forget_seen();
        INSTALLING.store(false, std::sync::atomic::Ordering::SeqCst);
    });
}

fn own_status() -> ClaudeView {
    if usable() {
        let mut v = status();
        if let Some((name, value)) = saved_token() {
            v.cred_kind = Some(if name == "ANTHROPIC_API_KEY" { "api_key" } else { "oauth_token" }.into());
            v.last4 = Some(value.chars().rev().take(4).collect::<Vec<_>>().into_iter().rev().collect());
            v.label = format!("Your Claude · {} on this server", if name == "ANTHROPIC_API_KEY" { "API key" } else { "subscription" });
        }
        return v;
    }
    let none = |title: &str, detail: String| ClaudeView { kind: "none".into(), title: title.into(), label: "Claude · not ready".into(), detail, cred_kind: Some("local".into()), ..Default::default() };
    if claude_bin().is_some() {
        return none("Claude Code is installed here - sign in to it", "Connect your Claude Pro or Max subscription, or paste an Anthropic API key. It stays on this server and is used only by your agent.".into());
    }
    install_in_background();
    if INSTALLING.load(std::sync::atomic::Ordering::SeqCst) {
        return none("Installing Claude Code on this server…", "Anthropic's installer is running for you; it takes under a minute. Sign-in comes next.".into());
    }
    match INSTALL.lock().unwrap().clone() {
        Some(Err(e)) => none("Claude Code could not be installed here", format!("{e}. Run curl -fsSL https://claude.ai/install.sh | bash in the Terminal to see why.")),
        _ => none("Claude Code is not installed here", why_not()),
    }
}

/// A `claude` run with this token or key answers (secrets.rs checks one so
/// before it is kept in Secrets Manager).
pub(crate) fn check_claude(token: &str) -> Result<(), String> {
    let t = token.trim();
    let name = token_var(t).ok_or("that is neither an Anthropic API key (sk-ant-api…) nor a Claude token (sk-ant-oat…)")?;
    let claude = claude_bin().ok_or("Claude Code is not installed here yet - wait for its install, then connect")?;
    let other = if name == "ANTHROPIC_API_KEY" { "CLAUDE_CODE_OAUTH_TOKEN" } else { "ANTHROPIC_API_KEY" };
    let script = format!("unset {other}; {} -p --max-turns 1 'Reply with the single word OK.'", crate::api::shell_quote(&claude));
    let out = crate::host::runner::output_within(&script, &[(name, t)], Duration::from_secs(90)).ok_or("Claude did not answer within 90 s")?;
    if said_ok(&out) { Ok(()) } else { Err(format!("Anthropic did not accept it: {}", out.lines().last().unwrap_or("no answer").trim())) }
}

/// Keep a token or key - once a `claude` run with it has answered.
fn connect(token: &str) -> Result<ClaudeView, String> {
    let t = token.trim();
    let name = token_var(t).ok_or("that is neither an Anthropic API key (sk-ant-api…) nor a Claude token (sk-ant-oat…)")?;
    let claude = claude_bin().ok_or("Claude Code is not installed here yet - wait for its install, then connect")?;
    // The other variable emptied: a key in the login shell must not answer
    // for the token being checked.
    let other = if name == "ANTHROPIC_API_KEY" { "CLAUDE_CODE_OAUTH_TOKEN" } else { "ANTHROPIC_API_KEY" };
    let script = format!("unset {other}; {} -p --max-turns 1 'Reply with the single word OK.'", crate::api::shell_quote(&claude));
    let out = crate::host::runner::output_within(&script, &[(name, t)], Duration::from_secs(90)).ok_or("Claude did not answer within 90 s")?;
    // The answer itself, not a word inside it: "Failed to authenticate ...
    // OAuth access token is invalid" has "ok" in "token".
    if !said_ok(&out) {
        return Err(format!("Anthropic did not accept it: {}", out.lines().last().unwrap_or("no answer").trim()));
    }
    let f = token_file();
    std::fs::create_dir_all(f.parent().unwrap()).map_err(|e| e.to_string())?;
    std::fs::write(&f, format!("{name}={t}\n")).map_err(|e| format!("{}: {e}", f.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o600));
    }
    forget_seen();
    Ok(own_status())
}

fn said_ok(out: &str) -> bool {
    out.lines().map(str::trim).filter(|l| !l.is_empty()).last().is_some_and(|l| l.trim_end_matches(['.', '!']).eq_ignore_ascii_case("ok"))
}

/// The token file deleted (secrets.rs moves it into Secrets Manager first).
pub(crate) fn forget_token() -> Result<(), String> {
    forget()
}

fn forget() -> Result<(), String> {
    forget_seen();
    match std::fs::remove_file(token_file()) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

fn status() -> ClaudeView {
    ClaudeView {
        kind: "own".into(),
        title: "Claude on this computer".into(),
        label: "Your Claude · this computer".into(),
        detail: "Cove's agent runs the `claude` installed here, signed in as you. ndexr is not asked, and does not meter or limit it.".into(),
        ..Default::default()
    }
}

/// A run id: its start, sortable, and the platform's alphabet (valid_run_id).
fn new_id() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default();
    format!("{}-{:09}-local", t.as_secs(), t.subsec_nanos())
}

fn valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() < 100 && !id.starts_with(['.', '-']) && id.chars().all(|c| c.is_ascii_alphanumeric() || "-_".contains(c))
}

/// The claude model for one of Cove's names: "sub-opus" → "opus".
fn model_name(m: &str) -> String {
    let m = m.trim().trim_start_matches("sub-");
    if m.is_empty() || !m.chars().all(|c| c.is_ascii_alphanumeric() || "-._:[]".contains(c)) { "opus".into() } else { m.to_owned() }
}

/// What a mode lets the turn do. Build edits and runs commands without asking
/// - the person's own machine, own Claude, own project folder, as the
/// platform's Build does; Plan and Ask read and change nothing.
fn permission(mode: Option<&str>) -> &'static str {
    match mode {
        Some("plan" | "ask") => "plan",
        // Edits files; a command needs a permission no one is there to give
        // in -p, so none runs.
        Some("supervised") => "acceptEdits",
        _ => "bypassPermissions",
    }
}

fn run(domain: &str, prompt: &str, model: &str, cwd: Option<&str>, mode: Option<&str>, fresh: bool) -> Result<String, String> {
    let d = domain.trim().to_ascii_lowercase();
    run_in(runs(), thread(&d), domain, prompt, model, cwd, mode, fresh)
}

/// A turn on the person's own Amazon Bedrock (a `bedrock:<model id>` from
/// the picker), started here as this account, its files in `runs` and
/// `thread` - the platform's own layout on ndexr's servers (host.rs
/// agent_run_as), so it is a turn of the same thread, polled, listed and
/// stopped like the others (operator, 2026-12-02: "I expected I would see
/// bedrock in a drop down in my cove thread").
pub(crate) fn run_bedrock(runs: PathBuf, thread: PathBuf, domain: &str, prompt: &str, model: &str, cwd: Option<&str>, mode: Option<&str>) -> Result<String, String> {
    run_in(runs, thread, domain, prompt, model, cwd, mode, false)
}

#[allow(clippy::too_many_arguments)]
fn run_in(runs: PathBuf, td: PathBuf, domain: &str, prompt: &str, model: &str, cwd: Option<&str>, mode: Option<&str>, fresh: bool) -> Result<String, String> {
    let domain = domain.trim().to_ascii_lowercase();
    if !crate::host::is_host_name(&domain) {
        return Err(format!("{domain}: not a domain name"));
    }
    if prompt.trim().is_empty() {
        return Err("say what you want done".into());
    }
    if let Some(why) = models::is_local(model).then(models::paused).flatten() {
        return Err(crate::api::models_disabled(&why));
    }
    let dir = cwd.map(str::trim).filter(|c| Path::new(c).is_dir()).map(str::to_owned).unwrap_or_else(|| crate::host::project_dir(&crate::host::saved_settings()));
    std::fs::create_dir_all(&runs).and_then(|_| std::fs::create_dir_all(&td)).map_err(|e| e.to_string())?;
    let agent = agent_of(model);
    let bedrock = model.strip_prefix("bedrock:");
    // Its AWS sign-in first: a turn that cannot reach Bedrock says so now,
    // not as an empty run.
    let bedrock_env = match bedrock {
        Some(_) => crate::host::secrets::bedrock_env()?,
        None => Vec::new(),
    };
    let key = agent_key(model);
    // `fresh`: a saved thread brought back "as it was" starts a new session.
    let resume = if fresh { None } else { last_session(&td, &runs, &key) };
    let resuming = resume.is_some();
    // The thread is Cove's, not the agent's: what other agents were asked and
    // answered since this one last spoke in it goes in front of the request,
    // so a thread moved from Claude to Codex (or back) carries on.
    let handed = if fresh { None } else { handoff(&domain, &td, &runs, &key) };
    let id = new_id();
    let f = |ext: &str| runs.join(format!("{id}.{ext}"));
    let sent = match &handed {
        Some(h) => format!("{h}{prompt}"),
        None => prompt.to_owned(),
    };
    std::fs::write(f("prompt"), &sent).map_err(|e| e.to_string())?;
    std::fs::write(td.join(format!("{id}.prompt")), prompt).map_err(|e| e.to_string())?;
    let q = |p: PathBuf| crate::api::shell_quote(&p.display().to_string());
    // Which agent ran it, so its thread carries on in that agent's session.
    if key != "claude" {
        std::fs::write(f("agent"), &key).map_err(|e| e.to_string())?;
    }
    let (p, st, e, d) = (f("prompt"), f("stream"), f("err"), f("done"));
    let look = if agent == "opencode" { opencode::write_look(&f("look")) } else { None };
    let script = if agent == "acp" {
        let spec = acp::Spec { model: model.to_owned(), dir: dir.clone(), mode: mode.map(str::to_owned), resume: resume.clone(), prompt: p.clone(), stream: st.clone() };
        let file = f("acp.json");
        std::fs::write(&file, serde_json::to_string(&spec).map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
        acp::script(&file, &spec, &e, &d)?
    } else if agent == "codex" {
        let bin = codex::bin().ok_or_else(codex::why_not)?;
        codex::script(&bin, &codex::Turn { dir: &dir, model, mode, resume: resume.as_deref(), prompt: &p, stream: &st, err: &e, done: &d })
    } else if agent == "opencode" {
        opencode::script(&opencode::Turn { dir: &dir, model: models::id(model), mode, resume: resume.as_deref(), prompt: &p, stream: &st, err: &e, done: &d, look: look.as_deref() })?
    } else {
    let claude = claude_bin().ok_or("no claude here - install Claude Code, then claude login")?;
    // A conversation Claude does not answer: the same message once more, in a
    // new one told what the thread said (agent_full.rs).
    let told = if fresh { None } else { handoff(&domain, &td, &runs, "") }.unwrap_or_default();
    std::fs::write(f("again"), format!("{told}[From Cove, not typed by the person: the message below was sent before and Claude stopped answering. Some of it may be done already: look at the files first, and do no step twice.]\n\n{prompt}")).map_err(|e| e.to_string())?;
    format!(
        "cd {dir} || exit 1; turn() {{ {claude} -p --output-format stream-json --verbose --model {model} --permission-mode {perm}{deny} --append-system-prompt {brief} \"$@\"; }}; turn{resume} < {prompt} > {stream} 2> {err}; rc=$?; if {missed}; then turn < {again} >> {stream} 2>> {err}; rc=$?; fi; echo $rc > {done}",
        missed = crate::host::agent_full::unanswered_test(&q(f("stream"))),
        again = q(f("again")),
        dir = crate::api::shell_quote(&dir),
        claude = crate::api::shell_quote(&claude),
        // On Bedrock, Claude is a Bedrock model id: the one picked for this
        // turn, else the one the person set (secrets.rs).
        model = crate::api::shell_quote(&bedrock.map(str::to_owned).or_else(crate::host::secrets::bedrock_model).unwrap_or_else(|| model_name(model))),
        perm = permission(mode),
        // Supervised runs no commands: acceptEdits alone would still run any
        // the person's own settings allow.
        deny = if mode == Some("supervised") { " --disallowedTools Bash" } else { "" },
        // The mode by the selector's name (project/modes.rs): without it, an
        // Ask turn saw only Claude Code's "plan mode" and called it that.
        brief = crate::api::shell_quote(&crate::project::modes::brief(mode)),
        resume = resume.map(|s| format!(" --resume {}", crate::api::shell_quote(&s))).unwrap_or_default(),
        prompt = q(f("prompt")),
        stream = q(f("stream")),
        err = q(f("err")),
        done = q(f("done")),
    )
    };
    let mut cmd = Command::new(crate::host::runner::login_shell());
    crate::host::runner::forget_loaded_modules(&mut cmd);
    cmd.args(["-lc", &crate::host::runner::with_path(&script)]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
    for (name, value) in crate::host::agent_full::LIMITS {
        if std::env::var_os(name).is_none() {
            cmd.env(name, value);
        }
    }
    if let Some((name, value)) = saved_token() {
        cmd.env(name, value);
    }
    if let Some(k) = codex::saved_key().filter(|_| agent == "codex" || key == "acp:codex") {
        cmd.env("CODEX_API_KEY", k);
    }
    // OpenCode's whole configuration for the turn: the model server as its
    // only provider, the mode's permissions, nothing fetched or updated.
    if agent == "opencode" {
        let rules = f("rules.md");
        std::fs::write(&rules, opencode::rules(mode, Path::new(&dir), look.as_deref())).map_err(|e| e.to_string())?;
        cmd.envs(opencode::env(models::id(model), mode, &rules, Path::new(&dir))?);
        // One database per thread. Every run shared ~/.local/share/opencode/
        // opencode.db, and two at once lock it: a map.ndexr.io turn hit
        // "SQLiteError: database is locked" and then sat 19 hours with no
        // output (2026-12-19). A thread's own opens in 1 s against 2 s for the
        // shared 45 MB one. A thread whose session lives in the shared
        // database keeps it until it starts afresh, so its history stays.
        let db = td.join("opencode.db");
        if !resuming || db.exists() {
            cmd.env("OPENCODE_DB", &db);
        }
    }
    // What the person keeps in their AWS Secrets Manager, and Bedrock: after
    // the files, so a key kept there wins. A turn picked on Bedrock gets its
    // AWS sign-in and that model whatever the default is.
    match bedrock {
        // Claude on Bedrock: Claude Code's own Bedrock support.
        Some(id) if id.contains("anthropic.") => {
            cmd.env_remove("ANTHROPIC_API_KEY").env_remove("CLAUDE_CODE_OAUTH_TOKEN");
            cmd.envs(bedrock_env);
            cmd.env("ANTHROPIC_MODEL", id);
        }
        // Any other Bedrock model (Ergo): the same agent through Cove's
        // gateway (secrets/gateway.rs), which speaks Converse on its behalf.
        Some(id) => {
            let (port, token) = crate::host::secrets::gateway::ensure()?;
            cmd.env_remove("CLAUDE_CODE_OAUTH_TOKEN").env_remove("CLAUDE_CODE_USE_BEDROCK");
            cmd.env("ANTHROPIC_BASE_URL", format!("http://127.0.0.1:{port}"))
                .env("ANTHROPIC_API_KEY", token)
                .env("ANTHROPIC_MODEL", id)
                // Its quick side calls (titles, summaries) go to the same model.
                .env("ANTHROPIC_DEFAULT_HAIKU_MODEL", id)
                .env("ANTHROPIC_SMALL_FAST_MODEL", id)
                .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
        }
        None => {
            cmd.envs(crate::host::secrets::env_for(true));
        }
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        // Its own group, so Stop ends claude and everything it started.
        cmd.process_group(0);
    }
    let child = cmd.spawn().map_err(|e| format!("could not start {agent}: {e}"))?;
    std::fs::write(f("pid"), child.id().to_string()).map_err(|e| e.to_string())?;
    // Reaped on a thread of its own: no zombie for the poll to mistake.
    std::thread::spawn(move || {
        let mut child = child;
        let _ = child.wait();
    });
    Ok(id)
}

/// The claude session of the thread's newest finished turn, to carry on.
fn last_session(td: &Path, runs: &Path, agent: &str) -> Option<String> {
    let mut ids = crate::host::threads::current(td, prompts(td));
    ids.reverse();
    ids.iter().filter(|id| runs.join(format!("{id}.done")).is_file() && ran(runs, id) == agent).find_map(|id| {
        let text = std::fs::read_to_string(runs.join(format!("{id}.stream"))).ok()?;
        match agent {
            "codex" => codex::session_of(&text),
            "opencode" => opencode::session_of(&text),
            a if a.starts_with("acp:") => acp::session_of(&text),
            _ => text.lines().rev().find_map(|l| serde_json::from_str::<Value>(l).ok()?["session_id"].as_str().map(str::to_owned)),
        }
    })
}

/// Which agent runs a model: OpenAI's Codex for gpt-*, OpenCode for a model
/// on the deployment's model server, Claude Code for the rest.
pub fn agent_of(model: &str) -> &'static str {
    if model.starts_with("acp:") {
        "acp"
    } else if codex::is_codex(model) {
        "codex"
    } else if models::is_local(model) {
        "opencode"
    } else {
        "claude"
    }
}

/// Which agent a turn ran on, as its thread remembers it: the runner, and
/// for ACP which agent ("acp:gemini"), whatever model it was given.
pub fn agent_key(model: &str) -> String {
    match crate::project::agents::parse(model) {
        Some((a, _)) => format!("acp:{}", a.id),
        None => agent_of(model).to_owned(),
    }
}

/// What a thread said since agent `key` last spoke in it (all of it, when it
/// never has), as words in front of its next request; None when it missed
/// nothing. Agents cannot read each other's sessions, so this is how one
/// picks up where another left off (operator, 2026-12-20: switching agents
/// within a thread).
pub(crate) fn handoff(domain: &str, td: &Path, runs: &Path, key: &str) -> Option<String> {
    let ids = crate::host::threads::current(td, prompts(td));
    let done = |id: &String| runs.join(format!("{id}.done")).is_file();
    let from = ids.iter().rposition(|id| done(id) && ran(runs, id) == key).map_or(0, |i| i + 1);
    let missed: Vec<&String> = ids[from..].iter().filter(|id| done(id) && ran(runs, id) != key).collect();
    if missed.is_empty() {
        return None;
    }
    let turns: Vec<AgentTurn> = missed
        .iter()
        .map(|id| {
            let chunk = poll_in(runs, id, 0).unwrap_or_default();
            let prompt = std::fs::read_to_string(td.join(format!("{id}.prompt"))).unwrap_or_default();
            AgentTurn { id: (*id).clone(), prompt, events: chunk.events, done: true, by: agent_name(&ran(runs, id)), at: 0, agent: String::new() }
        })
        .collect();
    let md = crate::project::agent_keep::markdown(&crate::project::agent_keep::compact(domain, &turns, 0));
    // The newest of it when long: a handoff is context, not the request.
    const MAX: usize = 16_000;
    let md = match md.char_indices().nth_back(MAX) {
        Some((cut, _)) => format!("(earlier turns left out)\n{}", &md[cut..]),
        None => md,
    };
    let joined = if from == 0 { "You are joining this thread: other agents worked in it before you." } else { "Other agents worked in this thread since your last turn in it." };
    use crate::project::agents::{HANDOFF_END, HANDOFF_HEAD};
    Some(format!("{HANDOFF_HEAD}\n{joined} What they were asked, what they answered and the tools they used, oldest first. The files in the project are as they left them.\n\n{md}{HANDOFF_END}"))
}

/// Who answered turn `id`, for its thread: empty on Claude Code, the agent
/// most turns run on, so only a turn on another agent carries a name.
pub fn turn_agent(runs: &Path, id: &str) -> String {
    match ran(runs, id).as_str() {
        "claude" => String::new(),
        k => agent_name(k),
    }
}

/// An agent as people call it: "Claude Code", "Codex", "Gemini CLI".
pub fn agent_name(key: &str) -> String {
    match key {
        "claude" => "Claude Code".into(),
        "codex" => "Codex".into(),
        "opencode" => "OpenCode".into(),
        k => crate::project::agents::name_of(k).map_or_else(|| k.to_owned(), str::to_owned),
    }
}

/// The agent for `model` can run here.
fn agent_usable(model: &str) -> bool {
    match agent_of(model) {
        "acp" => acp::usable(),
        "codex" => codex::usable(),
        "opencode" => opencode::usable(),
        _ => usable(),
    }
}

/// Why the agent for `model` cannot run here, in words for the person.
fn agent_why_not(model: &str) -> String {
    match agent_of(model) {
        "acp" => "Cove installs agents with the stack's Node.js, and this computer has no ndexr stack: install the agent yourself so it is on PATH".into(),
        "codex" => codex::why_not(),
        "opencode" => opencode::why_not(),
        _ => why_not(),
    }
}

/// Which agent ran a turn (run wrote `<id>.agent`; none is Claude).
pub fn ran(runs: &Path, id: &str) -> String {
    std::fs::read_to_string(runs.join(format!("{id}.agent"))).map(|a| a.trim().to_owned()).ok().filter(|a| !a.is_empty()).unwrap_or_else(|| "claude".to_owned())
}

/// A thread's turns, oldest first.
fn prompts(td: &Path) -> Vec<String> {
    let mut ids: Vec<String> = std::fs::read_dir(td)
        .map(|r| r.flatten().filter_map(|e| e.file_name().to_str().and_then(|n| n.strip_suffix(".prompt")).map(str::to_owned)).collect())
        .unwrap_or_default();
    ids.retain(|id| valid_id(id));
    ids.sort();
    ids
}

fn alive(pid: u32) -> bool {
    Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().is_ok_and(|s| s.success())
}

fn poll(id: &str, offset: u64) -> Result<AgentChunk, String> {
    poll_in(&runs(), id, offset)
}

/// `poll`, in `runs`: this computer's own, or the platform's (a handoff
/// reads the thread where its turns ran).
fn poll_in(runs: &Path, id: &str, offset: u64) -> Result<AgentChunk, String> {
    use std::io::{Read, Seek, SeekFrom};
    if !valid_id(id) {
        return Err("bad run id".into());
    }
    let mut chunk = AgentChunk { offset, ..Default::default() };
    if let Ok(mut f) = std::fs::File::open(runs.join(format!("{id}.stream"))) {
        let _ = f.seek(SeekFrom::Start(offset));
        let mut buf = Vec::new();
        let _ = f.take(4 << 20).read_to_end(&mut buf);
        // Only whole lines: a line still being written waits for the next poll.
        let upto = buf.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
        for line in String::from_utf8_lossy(&buf[..upto]).lines() {
            crate::host::agent_events(line, &mut chunk);
        }
        chunk.offset = offset + upto as u64;
    }
    let done = std::fs::read_to_string(runs.join(format!("{id}.done"))).ok();
    let pid = std::fs::read_to_string(runs.join(format!("{id}.pid"))).ok().and_then(|p| p.trim().parse::<u32>().ok());
    let gone = done.is_none() && pid.is_some_and(|p| !alive(p));
    chunk.done = done.is_some() || gone;
    crate::host::agent_full::settle(&runs.join(format!("{id}.stream")), offset, &mut chunk);
    // Said once, on the poll that finds it over: claude's own words when it
    // ended badly before writing a result (not signed in, a bad model).
    if chunk.done && offset == chunk.offset {
        let rc = done.as_deref().map(str::trim).unwrap_or("");
        let stream = std::fs::read_to_string(runs.join(format!("{id}.stream"))).unwrap_or_default();
        let agent = ran(runs, id);
        let said = match agent.as_str() {
            "codex" => codex::answered(&stream),
            "opencode" => opencode::answered(&stream),
            a if a.starts_with("acp:") => acp::answered(&stream),
            _ => stream.contains("\"type\":\"result\""),
        };
        if gone || (rc != "0" && !said) {
            let err = std::fs::read_to_string(runs.join(format!("{id}.err"))).unwrap_or_default();
            let tail: Vec<&str> = err.lines().filter(|l| !l.trim().is_empty()).rev().take(4).collect();
            let why = if tail.is_empty() { format!("{} ended without an answer (exit {})", agent_name(&agent), if rc.is_empty() { "?" } else { rc }) } else { tail.into_iter().rev().collect::<Vec<_>>().join("\n") };
            chunk.events.push(AgentEvent { kind: "error".into(), text: why });
        }
    }
    Ok(chunk)
}

fn stop(id: &str) -> Result<bool, String> {
    if !valid_id(id) {
        return Err("bad run id".into());
    }
    let pid: u32 = std::fs::read_to_string(runs().join(format!("{id}.pid"))).ok().and_then(|p| p.trim().parse().ok()).ok_or("that run is not running")?;
    crate::host::runner::signal_group(pid, crate::host::runner::Sig::Term);
    Ok(Command::new("kill").args(["-TERM", &pid.to_string()]).status().is_ok_and(|s| s.success()))
}

fn history(domain: &str) -> Result<Vec<AgentTurn>, String> {
    let domain = domain.trim().to_ascii_lowercase();
    if !crate::host::is_host_name(&domain) {
        return Err(format!("{domain}: not a domain name"));
    }
    let td = thread(&domain);
    let ids = crate::host::threads::current(&td, prompts(&td));
    let from = ids.len().saturating_sub(12);
    Ok(ids[from..].iter().map(|id| turn_of(&td, id)).collect())
}

fn turn_of(td: &Path, id: &str) -> AgentTurn {
    let prompt = std::fs::read_to_string(td.join(format!("{id}.prompt"))).unwrap_or_default();
    let chunk = poll(id, 0).unwrap_or_default();
    let at = id.split('-').next().and_then(|s| s.parse().ok()).unwrap_or(0);
    AgentTurn { id: id.to_owned(), prompt, events: chunk.events, done: chunk.done, by: String::new(), at, agent: turn_agent(&runs(), id) }
}

/// `Query::AgentThreads` on this machine's own agent threads.
fn threads(domain: &str, op: &str, id: &str) -> Result<crate::api::ThreadsView, String> {
    let domain = domain.trim().to_ascii_lowercase();
    if !crate::host::is_host_name(&domain) {
        return Err(format!("{domain}: not a domain name"));
    }
    let td = thread(&domain);
    crate::host::threads::view(&td, prompts(&td), op, id, &|i| turn_of(&td, i))
}

/// The runs going among a thread's newest few.
fn going(td: &Path) -> usize {
    let runs = runs();
    prompts(td).iter().rev().take(6).filter(|id| !runs.join(format!("{id}.done")).exists() && std::fs::read_to_string(runs.join(format!("{id}.pid"))).ok().and_then(|p| p.trim().parse().ok()).is_some_and(alive)).count()
}

fn busy(domains: &[String]) -> std::collections::BTreeMap<String, u32> {
    domains
        .iter()
        .filter(|d| crate::host::is_host_name(d))
        .filter_map(|d| {
            let n = going(&thread(d)) as u32;
            (n > 0).then(|| (d.clone(), n))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn modes_and_models_map_to_claude() {
        assert_eq!(super::permission(Some("plan")), "plan");
        assert_eq!(super::permission(Some("ask")), "plan");
        assert_eq!(super::permission(None), "bypassPermissions");
        // Setup's Supervised: edits, no commands - never the full permission.
        assert_eq!(super::permission(Some("supervised")), "acceptEdits");
        assert_eq!(super::model_name("sub-opus"), "opus");
        assert_eq!(super::model_name("opus[1m]"), "opus[1m]");
        assert_eq!(super::model_name("x; rm -rf /"), "opus");
        let id = super::new_id();
        assert!(super::valid_id(&id), "{id}");
    }
}

#[cfg(test)]
mod handoff_tests {
    use super::*;

    /// A thread that went Claude, then Codex: Claude is told what Codex did,
    /// Codex nothing, and an agent joining is told all of it.
    #[test]
    fn an_agent_is_told_what_it_missed() {
        let root = std::env::temp_dir().join(format!("cove-handoff-{}", std::process::id()));
        let (runs, td) = (root.join("runs"), root.join("thread"));
        std::fs::create_dir_all(&runs).unwrap();
        std::fs::create_dir_all(&td).unwrap();
        let turn = |id: &str, agent: &str, asked: &str, line: &str| {
            std::fs::write(td.join(format!("{id}.prompt")), asked).unwrap();
            std::fs::write(runs.join(format!("{id}.stream")), format!("{line}\n")).unwrap();
            std::fs::write(runs.join(format!("{id}.done")), "0").unwrap();
            if agent != "claude" {
                std::fs::write(runs.join(format!("{id}.agent")), agent).unwrap();
            }
        };
        turn("1000-a", "claude", "make the plot blue", r#"{"type":"assistant","message":{"content":[{"type":"text","text":"It is blue now."}]}}"#);
        turn("1001-b", "acp:codex", "add tests", r#"{"type":"acp","kind":"text","text":"Added six tests."}"#);
        let to_claude = handoff("a.example.org", &td, &runs, "claude").expect("Claude missed Codex's turn");
        assert!(to_claude.contains("Added six tests.") && to_claude.contains("Codex"), "{to_claude}");
        assert!(!to_claude.contains("It is blue now."), "not what Claude said itself: {to_claude}");
        assert!(to_claude.starts_with(crate::project::agents::HANDOFF_HEAD) && to_claude.ends_with(crate::project::agents::HANDOFF_END));
        assert_eq!(handoff("a.example.org", &td, &runs, "acp:codex"), None, "Codex spoke last");
        let joining = handoff("a.example.org", &td, &runs, "acp:gemini").expect("all of it");
        assert!(joining.contains("It is blue now.") && joining.contains("Added six tests.") && joining.contains("joining"), "{joining}");
        assert_eq!(turn_agent(&runs, "1001-b"), "Codex");
        assert_eq!(turn_agent(&runs, "1000-a"), "", "Claude's turns carry no name");
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[cfg(test)]
mod own_server_tests {
    use super::*;

    /// A fresh "no" in the cache must not answer the look right after a
    /// connect: the connect clears it, so the next look reads the token.
    #[test]
    fn a_connect_is_not_answered_by_an_old_no() {
        *SEEN.lock().unwrap() = Some((Instant::now(), false));
        forget_seen();
        assert!(SEEN.lock().unwrap().is_none(), "the next usable() asks again");
    }

    /// A new server's first page asks for Messages and project names: a Cove
    /// on its own answers them empty, never with an error about a platform.
    #[test]
    fn a_cove_on_its_own_answers_the_first_page_quietly() {
        let inbox = answer_own(&Query::Inbox { all: false, chat: String::new(), find: String::new() }).expect("answered here").expect("not an error");
        assert_eq!(serde_json::from_value::<crate::api::InboxView>(inbox).unwrap(), crate::api::InboxView::default());
        let names = answer_own(&Query::ProjectNames { names: vec!["a.example.org".into()] }).expect("answered here").expect("not an error");
        assert_eq!(serde_json::from_value::<crate::api::ProjectNames>(names).unwrap(), crate::api::ProjectNames::default());
        let said = answer_own(&Query::ReadAloud { text: "hi".into() }).expect("answered here").unwrap_err();
        assert!(said.contains("without ndexr's servers") && !said.contains("src/r/host.r"), "{said}");
    }

    #[test]
    fn a_token_is_kept_in_the_variable_claude_reads() {
        assert_eq!(token_var("sk-ant-oat01-abc"), Some("CLAUDE_CODE_OAUTH_TOKEN"));
        assert_eq!(token_var("sk-ant-api03-abc"), Some("ANTHROPIC_API_KEY"));
        assert_eq!(token_var("hello"), None);
    }

    /// Measured 2026-11-27 with a made-up token: claude printed "Failed to
    /// authenticate. API Error: 401 OAuth access token is invalid." - which
    /// a "contains ok" check took as yes ("t-ok-en").
    #[test]
    fn only_an_answer_of_ok_is_a_yes() {
        assert!(said_ok("OK"));
        assert!(said_ok("ok.\n"));
        assert!(said_ok("some banner\nOK"));
        assert!(!said_ok("Failed to authenticate. API Error: 401 OAuth access token is invalid."));
        assert!(!said_ok(""));
        assert!(!said_ok("OK then, but no"));
    }
}

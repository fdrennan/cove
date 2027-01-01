//! The Agent tab beside the consoles: the open domain's agent, exec.ndexr.io's
//! workflow built into the IDE (operator, 2026-10-14). Each turn goes through
//! the platform's own host_run_claude (host.rs agent_run) into the domain's
//! thread - the same thread the in-app chat shows, resuming its last session -
//! and its stream-json is followed live (AgentPoll): what it says, every tool
//! it runs, its cost. Nothing here talks to a model itself.

// What a message is made of before it is sent: voice, its provenance, drafts.
pub(crate) mod drafts;
pub(crate) mod running;
pub(crate) mod spoken;
pub(crate) mod voice;

use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Key, RichText};

use crate::api::{AgentChunk, AgentEvent, AgentTurn, DomainInfo, FileText, Lang, Listing, Query};
use crate::backend::Backend;
use crate::ui::kit::{bar, theme};

use crate::project::models;
use crate::project::modes::MODES;

/// The Presenting mode's instruction, ahead of what was said or typed.
const PRESENTING: &str = "(Presenting: a live talk is going on. Keep what is on screen in step with it - move to the slide or section being spoken about, or make the one small change asked for. Change nothing when it already matches. Reply in one line; never stop to explain.)";

/// What a turn runs on, as each provider lists it now: every Claude model, on
/// a subscription (`sub-`: the person's own connected Claude, or the shared
/// seat) or on the API (operator, 2026-10-26: "all model options for claude
/// for users to pick, subscription or api too"); OpenAI's through the
/// platform's proxy (2026-11-09); the person's own Bedrock (2026-12-02).
/// Named and ordered by project/models.rs; the built-in list until read.
static OFFERED: std::sync::Mutex<(f64, Option<crate::api::OfferedModels>)> = std::sync::Mutex::new((f64::NEG_INFINITY, None));

fn offered() -> crate::api::OfferedModels {
    models::or_built_in(OFFERED.lock().unwrap().1.clone().unwrap_or_default())
}

/// Ask for the lists again every ten minutes (the host keeps them an hour).
fn refresh_offered(backend: &Backend, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    {
        let mut o = OFFERED.lock().unwrap();
        if now - o.0 < 600.0 {
            return;
        }
        o.0 = now;
    }
    // Each fills its own part; one that cannot be read leaves what is there.
    backend.query(Query::OfferedModels, ctx, |r: Result<crate::api::OfferedModels, String>| {
        if let Ok(v) = r {
            let mut o = OFFERED.lock().unwrap();
            let o = o.1.get_or_insert_default();
            (o.anthropic, o.openai) = (v.anthropic, v.openai);
        }
    });
    backend.query(Query::BedrockModels, ctx, |r: Result<crate::api::OfferedModels, String>| {
        if let Ok(v) = r {
            OFFERED.lock().unwrap().1.get_or_insert_default().bedrock = v.bedrock;
        }
    });
}

/// The deployment's model server and its models (host/localagent/models.rs),
/// as the host last listed them, and when they were asked for (ui time).
/// Never set where the deployment names no model server: the picker then has
/// no such group.
static LOCAL: std::sync::Mutex<(f64, Option<crate::api::LocalModelsView>)> = std::sync::Mutex::new((f64::NEG_INFINITY, None));

/// Why the model server is paused, while it is (host/localagent/models.rs).
fn local_paused() -> Option<String> {
    LOCAL.lock().unwrap().1.as_ref().and_then(|v| v.paused.clone())
}

/// Ask the host for the model server's list, at most every 20 s: a pause has
/// to show soon after it starts, and go soon after it ends.
fn refresh_local(backend: &Backend, ctx: &egui::Context) {
    let now = ctx.input(|i| i.time);
    {
        let mut l = LOCAL.lock().unwrap();
        if now - l.0 < 20.0 {
            return;
        }
        l.0 = now;
    }
    backend.query(Query::LocalModels, ctx, |r: Result<crate::api::LocalModelsView, String>| {
        if let Ok(v) = &r {
            NO_LOCAL.store(v.url.is_empty(), Ordering::Relaxed);
        }
        LOCAL.lock().unwrap().1 = r.ok().filter(|v| !v.url.is_empty());
    });
}

/// The host answered that there is no model server for this person: a
/// `local:` model they picked before would be refused (referral #1270). A
/// failed question changes nothing.
static NO_LOCAL: AtomicBool = AtomicBool::new(false);

/// A saved choice that can still run; one that cannot gives way to the default.
fn usable(model: &str, no_local: bool) -> bool {
    known(model) && !(no_local && model.starts_with("local:"))
}

/// "qwen · your model server": how a `local:` model is named in the picker,
/// "Disabled · qwen" while the server is paused (a phone shows the first word).
/// "Gemini CLI · agent": how an ACP agent is named, with the model asked of
/// it when one was.
fn local_label(model: &str) -> Option<String> {
    if let Some((a, m)) = crate::project::agents::parse(model) {
        return Some(match m {
            Some(m) => format!("{} {m} · agent", a.name),
            None => format!("{} · agent", a.name),
        });
    }
    let id = model.strip_prefix("local:")?;
    Some(if local_paused().is_some() { format!("Disabled · {id}") } else { format!("{id} · your model server") })
}

/// The model picker's list: subscription models, then API ones, a heading
/// over each.
fn model_menu(ui: &mut egui::Ui, model: &mut String) {
    // The deployment's own model server first (operator, 2026-12-07: the
    // internal models come first; Cove credit is gone): open models run on
    // OpenCode, with nothing of Anthropic's or OpenAI's in the turn. Then
    // Anthropic on a subscription, Anthropic on the API, OpenAI and Bedrock.
    let internal = LOCAL.lock().unwrap().1.clone();
    if let Some(v) = &internal {
        let host = v.url.split("://").nth(1).unwrap_or(&v.url).to_owned();
        ui.label(RichText::new(format!("Your model server · {host}")).size(10.5).strong().color(theme::hush()));
        if v.models.is_empty() {
            ui.label(RichText::new(v.error.as_deref().unwrap_or("it lists no models")).size(11.0));
        }
        if let Some(why) = &v.paused {
            ui.add(egui::Label::new(RichText::new(format!("Disabled: {why}")).size(11.0)).wrap());
        }
        ui.add_enabled_ui(v.paused.is_none(), |ui| {
            for id in &v.models {
                ui.selectable_value(model, format!("local:{id}"), RichText::new(id));
            }
        });
    }
    for (i, (head, rows)) in models::menu(&offered()).into_iter().enumerate() {
        if i > 0 || internal.is_some() {
            ui.separator();
        }
        ui.label(RichText::new(head).size(10.5).strong().color(theme::hush()));
        for (m, name) in rows {
            ui.selectable_value(model, m, RichText::new(name));
        }
    }
    // Other coding agents, each on its own sign-in, over the Agent Client
    // Protocol (project/agents.rs): Cove installs the one picked on its first
    // turn, and the thread carries on whichever answers.
    ui.separator();
    ui.label(RichText::new("Other coding agents · your sign-in").size(10.5).strong().color(theme::hush()));
    for a in crate::project::agents::AGENTS {
        ui.selectable_value(model, format!("acp:{}", a.id), RichText::new(a.name)).on_hover_text(format!("{} over the Agent Client Protocol. Signing in: {}", a.name, a.sign_in));
    }
}

/// The thread, with every run in it that is still going. Several go at once
/// (operator, 2026-10-15: "submitting multiple chats in parallel like
/// exec.ndexr.io does so we can add in thoughts instead of being blocked"):
/// each Send starts its own run, as exec's composer does, and each streams
/// into its own turn.
/// Seconds a thread's history may go unanswered before it is asked again.
const LOAD_AGAIN: f64 = 15.0;

/// Past threads of one domain (host/threads.rs): the list, and one opened.
#[derive(Default)]
struct Past {
    open: bool,
    loading: bool,
    list: Vec<crate::api::ThreadInfo>,
    reading: Option<(crate::api::ThreadInfo, Vec<AgentTurn>)>,
    error: String,
}

#[derive(Default)]
struct State {
    /// The domain whose thread is loaded.
    loaded_for: String,
    loading: bool,
    /// When the history was asked (ui time): unanswered after LOAD_AGAIN it
    /// is asked again, so the pane never sits on "loading the thread…" (the
    /// operator's lesson video, 2026-12-03).
    asked_at: f64,
    turns: Vec<AgentTurn>,
    /// Runs being followed, and how far into each one's stream.
    live: HashMap<String, u64>,
    /// Runs with a poll out.
    polling: HashSet<String>,
    /// Turns sent and not yet given a run id ("+N" keys stand in until then).
    starting: usize,
    costs: HashMap<String, f64>,
    /// Runs paid by the person's own plan: their cost is what the API would
    /// have charged, shown as such and never added to money spent (#736).
    subs: HashSet<String>,
    /// Code the agent gave while auto-run was on, for the consoles to take.
    outbox: Vec<(Lang, String)>,
    /// Asks typed while a run was going, waiting their turn, first first
    /// (operator review, 2026-11-28: "a visible queue per site ... asks become
    /// tickets, not interruptions"). The server keeps them and starts them
    /// when the thread is idle, this window open or not (host/queue.rs); this
    /// is what it last said.
    queue: Vec<crate::api::QueuedAsk>,
    /// When the queue was last asked for (ui time; 0 is not yet), and whether
    /// an answer is out.
    queue_at: f64,
    queue_out: bool,
    /// Messages on their way into the queue, and when to send each again.
    adding: Vec<(crate::api::QueueAsk, f64)>,
    /// The server may have started a turn this thread does not show yet.
    behind: bool,
    /// Words the server would not queue, for the box again, and why.
    refused: Option<(String, String)>,
    /// A turn's stand-in key ("+N") to the run id it was given, so the
    /// Inputs page can follow a turn it sent across the swap.
    aliases: HashMap<String, String>,
    /// The images a turn was sent with: (path, thumbnail), by turn id - its
    /// stand-in key until the run has an id.
    shots: HashMap<String, Vec<(String, egui::TextureHandle)>>,
    /// Runs that finished while Speak was on, to be said aloud (`tick`).
    to_speak: Vec<String>,
    /// The reply whose Listen was clicked, and how far it got: Ok(false)
    /// preparing, Ok(true) playing, Err why it could not be read. One at a
    /// time - a second Listen takes over.
    reading: Option<(String, Result<bool, String>)>,
    /// A thread that could not load while Cove restarted: which, and when to
    /// ask again - the thread on screen stays, no red line in its place.
    retry_for: String,
    retry_at: f64,
    /// Messages sent while Cove restarted: (turn key, the run asked for, when
    /// to send it again). Each goes once Cove answers (operator, 2026-11-22:
    /// "a restart is no longer scary with red text").
    resend: Vec<(String, Query, f64)>,
    /// A model or mode picked here, on its way to the server, which keeps it
    /// for the person's other windows (host/queue.rs `PICKED`).
    pick_out: Option<crate::api::AgentPick>,
    /// How many were picked here: an answer asked for before one is old.
    pick_n: u64,
    /// What the server last said was picked, and that for the bar to take.
    pick_known: crate::api::AgentPick,
    pick_in: Option<crate::api::AgentPick>,
}

impl State {
    /// A model or a mode was picked in this window.
    fn picked_here(&mut self, model: &str, mode: &str) {
        let p = self.pick_out.get_or_insert_default();
        if !model.is_empty() {
            p.model = model.to_owned();
        }
        if !mode.is_empty() {
            p.mode = mode.to_owned();
        }
        self.pick_n += 1;
    }

    /// The server's word on what is picked, asked for when `pick_n` was `n`.
    fn picked_there(&mut self, p: Option<crate::api::AgentPick>, n: u64) {
        let Some(p) = p.filter(|p| self.pick_n == n && *p != self.pick_known) else { return };
        self.pick_known = p.clone();
        self.pick_in = Some(p);
    }
}

/// A failure that is Cove restarting (a release) or the network blinking, not
/// an answer: the request is asked again, nothing is said in red.
fn restarting(e: &str) -> bool {
    let l = e.to_ascii_lowercase();
    ["restarting", "session has ended", "failed to fetch", "networkerror", "error sending request", "connection refused", "connection reset", "timed out", "502", "503", "504"].iter().any(|k| l.contains(k))
}

/// The fenced blocks of a reply that a console can run: ```r and ```python go
/// to the R session (Python through reticulate), ```bash / ```sh to the
/// Terminal. Untagged or other languages are shown, never run.
pub fn runnable(text: &str) -> Vec<(Option<Lang>, String)> {
    let mut out = Vec::new();
    let mut open: Option<(Option<Lang>, String)> = None;
    for line in text.lines() {
        let t = line.trim_start();
        match &mut open {
            None if t.starts_with("```") => {
                open = Some((crate::ui::kit::md::fence_lang(t.trim_start_matches('`')), String::new()));
            }
            None => {}
            Some(_) if t.starts_with("```") => {
                let (l, code) = open.take().unwrap();
                out.push((l, code.trim_end().to_owned()));
            }
            Some((_, code)) => {
                code.push_str(line);
                code.push('\n');
            }
        }
    }
    out
}

/// When a turn was sent, as the person reads a clock: "14:32" today,
/// "Nov 7 · 14:32" before, and on hover the whole date and how long ago. The
/// browser's own time zone; the desktop build says UTC.
fn sent_at(at: i64, now: i64) -> (String, String) {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    // (year, month 0-11, day, hour, minute) of a Unix time.
    #[cfg(target_arch = "wasm32")]
    let parts = |t: i64| {
        let d = js_sys::Date::new(&wasm_bindgen::JsValue::from_f64(t as f64 * 1000.0));
        (d.get_full_year() as i64, d.get_month() as usize, d.get_date() as i64, d.get_hours() as i64, d.get_minutes() as i64)
    };
    #[cfg(not(target_arch = "wasm32"))]
    let parts = |t: i64| {
        // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
        let (days, secs) = (t.div_euclid(86400), t.rem_euclid(86400));
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = doy - (153 * mp + 2) / 5 + 1;
        let month = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = yoe + era * 400 + if month <= 2 { 1 } else { 0 };
        (year, (month - 1) as usize, day, secs / 3600, secs % 3600 / 60)
    };
    let zone = if cfg!(target_arch = "wasm32") { "" } else { " UTC" };
    let (y, mo, d, h, mi) = parts(at);
    let (ny, nmo, nd, _, _) = parts(now);
    let clock = format!("{h:02}:{mi:02}{zone}");
    let short = if (y, mo, d) == (ny, nmo, nd) {
        clock.clone()
    } else if y == ny {
        format!("{} {d} · {clock}", MONTHS[mo])
    } else {
        format!("{} {d}, {y} · {clock}", MONTHS[mo])
    };
    let s = (now - at).max(0);
    let ago = match s {
        s if s < 60 => "just now".to_owned(),
        s if s < 3600 => format!("{} min ago", s / 60),
        s if s < 86400 => format!("{} h {} min ago", s / 3600, s % 3600 / 60),
        s => format!("{} days ago", s / 86400),
    };
    (short, format!("sent {} {d}, {y} at {clock} - {ago}", MONTHS[mo]))
}

/// The tail of the R console handed to the agent with a turn, and how to send
/// code back (operator, 2026-10-14: "the agent send things to the console in
/// real time ... like a single command").
fn with_console(prompt: &str, tail: &str) -> String {
    format!(
        "{prompt}\n\n---\nI am working in Cove, weaving the stack's scientific software into this domain's app. The end of my live R console (R, with Python through reticulate) is below. \
         To run something in it for me, reply with ONE fenced ```r block (```python for reticulate, ```bash for my terminal) - \
         the IDE runs it in that console with one click. Keep it to a single command or short block. \
         This project builds, starts and stops with .cove/build.sh, .cove/up.sh and .cove/down.sh, run from its root (.cove/app.env names its language and port; \
         .cove/<language>/ holds each type's build.sh, env.sh and run.sh; APP-CONTRACT.md) - run them when it makes sense; Cove's Build / Up / Down buttons run the same files. \
         Keep Cove's scripts in .cove/, never at the project's root: the root is the person's app. \
         Log through the project's own helper (r/log.r, log.py, log.js, log.jl or src/log.rs; one line format in every language) rather than print: \
         a start line, one line per request or session, each error, and log_fn() first in every R ui_*/server_*. The log is .cove/run/app.log, Cove's Logs tab. \
         Cove's App pane reloads when the project's files change, and nothing under .cove/ counts: for a change that takes several saves, build it in .cove/stage/ and move it into place when it is ready, \
         or create .cove/reload and App reloads only when you touch that file.\n\n```text\n{tail}\n```"
    )
}

/// What the switch beside the mic shows: the open site, if any, and whether
/// Exec (the agent of all the person's sites) is the one chosen.
#[derive(Clone, Default)]
pub struct Scope {
    pub site: Option<String>,
    pub exec_on: bool,
    pub exec_busy: bool,
}

/// The site's first label, so the switch fits beside the mic on a phone; the
/// whole host is in the hover.
fn site_word(host: &str) -> String {
    let w = host.split('.').next().unwrap_or(host);
    if w.chars().count() > 14 { format!("{}…", w.chars().take(13).collect::<String>()) } else { w.to_owned() }
}

/// One choice of several, the chosen one filled - the switch beside the mic
/// and Go's Listen (ide.rs listen_bar) draw the same way. Each item is (word,
/// hover, chosen, enabled); returns the index clicked.
pub fn segmented(ui: &mut egui::Ui, big: bool, items: &[(String, String, bool, bool)]) -> Option<usize> {
    let (size, h) = if big { (14.0, 36.0) } else { (12.0, 24.0) };
    let mut pick = None;
    // Outlined in the primary colour, the chosen word strong: in a pane-border
    // grey the switch sank into the composer row and who you were talking to
    // was hard to read in every theme (request #179, 2026-11-01).
    egui::Frame::new().fill(theme::bg()).stroke(egui::Stroke::new(1.5, theme::primary())).corner_radius(10).inner_margin(egui::Margin::same(2)).show(ui, |ui| {
        ui.spacing_mut().item_spacing.x = 2.0;
        for (i, (word, tip, on, enabled)) in items.iter().enumerate() {
            let text = RichText::new(word).size(size).color(if *on { theme::bg() } else { theme::text() });
            let text = if *on { text.strong() } else { text };
            let b = egui::Button::new(text).fill(if *on { theme::primary() } else { egui::Color32::TRANSPARENT }).stroke(egui::Stroke::NONE).corner_radius(8).min_size(egui::vec2(0.0, h));
            if ui.add_enabled(*enabled, b).on_hover_text(tip.as_str()).clicked() {
                pick = Some(i);
            }
        }
    });
    pick
}

/// Site | Exec, the chosen one filled. Some(true) when Exec was clicked,
/// Some(false) for the site.
pub fn scope_toggle(ui: &mut egui::Ui, sc: &Scope, big: bool) -> Option<bool> {
    let (word, tip) = match &sc.site {
        Some(host) => (site_word(host), format!("{host}'s agent - it works in this site's folder")),
        None => ("Site".to_owned(), "open a project first".to_owned()),
    };
    let dot = if sc.exec_busy { " ●" } else { "" };
    // Exec first, then the site (operator, 2026-11-22: "move exec to left of
    // site name").
    let items = [
        (format!("Exec{dot}"), "the executive agent of all your sites - one thread across every domain".to_owned(), sc.exec_on, true),
        (word, tip, !sc.exec_on, sc.site.is_some()),
    ];
    segmented(ui, big, &items).map(|i| i == 0)
}

/// A saved thread to carry into the next turn (agent_keep.rs `carried`).
#[derive(Clone)]
pub struct Carry {
    /// .cove/agent/thread.md as it was saved.
    pub text: String,
    /// Where it was saved: "version abc1234 (Nov 27 18:40)".
    pub from: String,
    /// A fresh session from that thread alone; else on top of the current one.
    pub as_it_was: bool,
}

/// The decision a reply asks for: its last line starting `DECISION:`, as
/// the question and the options written in [brackets] after it.
fn decision_in(events: &[AgentEvent]) -> Option<(String, Vec<String>)> {
    let text: String = events.iter().filter(|e| e.kind == "text").map(|e| e.text.as_str()).collect::<Vec<_>>().join("\n");
    let line = text.lines().rev().map(|l| l.trim().trim_start_matches(['*', '#', '>', ' ']).trim()).find(|l| l.starts_with("DECISION:") || l.starts_with("DECISION NEEDED:"))?;
    // `**DECISION:** …` leaves the bold's close on the question.
    let rest = line.split_once(':').map_or("", |(_, r)| r).trim().trim_start_matches(['*', '_']).trim();
    let mut options = Vec::new();
    let mut question = String::new();
    let mut s = rest;
    while let Some(a) = s.find('[') {
        question.push_str(&s[..a]);
        let Some(b) = s[a..].find(']') else { break };
        let o = s[a + 1..a + b].trim();
        if !o.is_empty() {
            options.push(o.to_owned());
        }
        s = &s[a + b + 1..];
    }
    question.push_str(s);
    let question = question.trim().trim_end_matches(['-', ':', ' ']).to_owned();
    (!question.is_empty()).then_some((question, options))
}

/// How many projects' threads are kept while their tabs are away.
const THREADS_KEEP: usize = 24;

/// How long the same message counts as a repeat of the one just sent.
const DUP_SECS: f64 = 30.0;

/// The same words with the same files: five came 3 to 9 minutes apart and each
/// ran a whole turn (referral #1333, 2026-12-29).
const DUP_FILES_SECS: f64 = 600.0;

/// `said` (the words and any files) is `last` sent again within DUP_SECS, or
/// DUP_FILES_SECS when it carries files (case and spacing aside).
fn is_repeat(last: &(String, f64), said: &str, files: bool, now: f64) -> bool {
    let norm = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    let within = if files { DUP_FILES_SECS } else { DUP_SECS };
    !last.0.is_empty() && now - last.1 < within && norm(&last.0) == norm(said)
}

/// How long after a lost answer the thread is looked at: the platform's R
/// takes 10 to 13 s to write a run down (measured 2026-12-29 and -30).
const LOOK_SECS: f64 = 20.0;

/// The run in `turns` that was asked `prompt` at `since` or later (two minutes
/// of clock difference allowed) and is not one of `known`. Words with a / are
/// left out: the server respells paths.
fn begun(turns: &[AgentTurn], prompt: &str, since: i64, known: &[String]) -> Option<String> {
    let plain = |s: &str| s.split_whitespace().filter(|w| !w.contains('/')).collect::<Vec<_>>().join(" ");
    let words = plain(prompt);
    if words.is_empty() {
        return None;
    }
    turns.iter().rev().find(|t| t.by.is_empty() && t.at + 120 >= since && !known.contains(&t.id) && plain(&t.prompt).contains(&words)).map(|t| t.id.clone())
}

pub struct AgentPane {
    st: Arc<Mutex<State>>,
    /// The threads of the projects switched away from, each with when it
    /// was left: coming back shows it at once, as it was, its runs followed
    /// on from where they were (operator review, 2026-11-28: "every tab
    /// switch reloads the thread", "loading the thread…" on each switch).
    parked: HashMap<String, (Arc<Mutex<State>>, f64)>,
    /// The console's last lines as show() last had them, for a queued ask
    /// started from tick().
    console_tail: String,
    /// Replies with a decision whose report has been unfolded.
    open_reports: HashSet<String>,
    /// A decision answered in the person's own words, per reply, as typed.
    own_answer: HashMap<String, String>,
    input: String,
    /// The model for the site shown: the one last picked on it (kept per
    /// site in egui's persisted memory, exec_bar), else `default_model`.
    model: String,
    /// How the next turn may act (`MODES`).
    mode: &'static str,
    asked: f64,
    /// Turns sent from this pane, for their stand-in keys.
    sent: u64,
    /// Hand the console's tail to the agent with each turn.
    pub share_console: bool,
    /// A thread kept with a save, brought back for the next turn (the Git
    /// window's "Bring back the agent's thread"; project/agent_keep.rs).
    pub carry: Option<Carry>,
    /// Run the code the agent replies with as it arrives, without a click.
    auto_run: Arc<AtomicBool>,
    /// A Run was clicked this frame: the IDE brings that console forward
    /// (operator, 2026-12-02: "it should open up the console when i push it
    /// not remain on the agents tab"). Code run on its own, as it arrives,
    /// leaves the view where it is.
    pub ran_by_hand: Option<Lang>,
    /// The R console under the thread (Ide draws it).
    pub split: bool,
    /// The composer's height last frame. The thread takes what is left above
    /// it: a fixed 64 px guess left the + / mic / send row under the window's
    /// bottom edge (operator, 2026-10-15: "i cant see buttons at the bottom").
    composer_h: f32,
    /// How much of each streaming turn's text is on screen: a reply types in
    /// at a pace that keeps up with it, rather than landing in 700 ms lumps
    /// (operator, 2026-10-15: "chat section should feel smooth and fluid").
    reveal: HashMap<String, f64>,
    /// The tool steps a person opened, by (turn, group).
    open_tools: HashSet<(String, usize)>,
    /// Speak instead of typing (voice.rs).
    mic: crate::ui::agent::voice::Mic,
    /// Whose draft the box holds, and the text last kept for it (drafts.rs).
    draft_for: String,
    draft_saved: String,
    /// What the mic dictated into the box, as it came: shown in its own ink
    /// and sent tagged, so the agent knows what was said and what was typed
    /// (spoken.rs).
    spoken: Vec<String>,
    /// Shown in Go: the composer's mic and Send drawn big (ide.rs go_agent).
    pub big: bool,
    /// Go's Listen button beside the mic (mode, enabled, hover), set by ide.rs
    /// for the frame; None draws none. A click comes back as `listen_clicked`.
    pub listen: Option<(crate::ui::agent::voice::ListenMode, bool, String)>,
    pub listen_clicked: bool,
    /// Seconds between Listen's pieces (voice.rs PIECES), picked beside the
    /// mode (ide.rs keeps the one value for every composer), and the seconds
    /// until the next piece while Listen is on.
    pub listen_secs: u32,
    pub listen_left: Option<u32>,
    /// Why the last Paste (paste.rs) got nothing, until the next one works.
    paste_err: Option<String>,
    paste_err_at: f64,
    /// The last message sent from this pane (its text and when), and the note
    /// shown when the same one is sent again within DUP_SECS: it is not run a
    /// second time (operator review, 2026-11-29: "its still under a 5xx" sent
    /// twice in one minute started two runs on the same problem).
    last_sent: (String, f64),
    dup_note: Option<String>,
    /// Which agent the composer talks to, drawn beside the mic (ide.rs sets
    /// it when one agent is shown at a time; None side by side, where both
    /// are on screen).
    pub scope: Option<Scope>,
    /// The execution bar folded to its one-line summary (exec_bar).
    exec_folded: bool,
    /// Only the composer: the thread, its status rows and what it works from
    /// put away, the domain/Exec switch at the top of the pane (operator,
    /// 2026-11-17: "collapse the output of the agents section so we only see
    /// the panel for submissions").
    pub thread_folded: bool,
    /// New thread / Threads clicked in the bar; `show` acts on them, where the
    /// backend and the domain are at hand.
    want_new_thread: bool,
    want_threads: bool,
    /// Each running turn: how many events it had, and when that last grew -
    /// a turn quiet for long gets the stall hint (host/agent_full.rs).
    quiet: std::collections::HashMap<String, (usize, f64)>,
    /// Past threads of the domain shown: the list, one opened to read.
    past: Arc<Mutex<Past>>,
    /// The pane was too short for a thread last frame (it folds by itself).
    short_pane: bool,
    /// The scope a click beside the mic chose: true = Exec (ide.rs takes it).
    pub scope_pick: Option<bool>,
    /// Where the thread showed last frame and how far it was scrolled: a
    /// selection dragged past its edge scrolls it on.
    thread_rect: egui::Rect,
    thread_off: f32,
    /// A run picked in the list of those running: the thread scrolls to it.
    go_turn: Option<String>,
    /// A run stopped from that list.
    stop_turn: Option<String>,
    /// Where each turn ended in the thread when last drawn.
    turn_ends: HashMap<String, f32>,
    /// The thread opens at its newest turn (operator, 2026-12-01: "each time
    /// i go to the agents tab, the scrollbar is all the way to the top"):
    /// set when the tab comes back after not being drawn, or a thread's turns
    /// arrive, and spent by one scroll to the bottom.
    jump_bottom: bool,
    drawn_frame: u64,
    had_turns: bool,
    /// What the agent works from in this domain (commons' layers): its docs
    /// and the recipes they hold.
    know: Arc<Mutex<Know>>,
    /// The "works from" panel is open.
    show_know: Option<bool>,
    /// Files to open in Files (a doc, a file a turn changed); Ide takes them.
    pub open: Vec<String>,
    /// Files attached to the next message (operator, 2026-10-15: "need to be
    /// able to upload files and supporting docs through cove agent"):
    /// uploaded at once into the domain's supporting_docs/, named in the
    /// prompt when it is sent.
    attached: Arc<Mutex<Vec<Attached>>>,
    /// Set on the Exec tab's pane: what its strip says instead of
    /// "this site", and the namespace its widgets' ids live in - so the
    /// Agents and Exec panes can both be on screen without sharing an input box.
    pub scope_label: Option<String>,
    /// What a message is about (operator, 2026-11-17: Files' own agent
    /// folded in here - "consolidating all the options in agents and files
    /// ... in a single interface"): 0 the whole site, 1 the file open in
    /// Files, 2 the folder its tree is in. ide.rs sets the file and folder
    /// every frame; Exec ignores it.
    pub focus: u8,
    pub focus_file: Option<String>,
    pub focus_folder: String,
    /// A file-focused message was sent: ide.rs saves the open file first.
    pub wants_save: bool,
    /// The host whose empty thread took the keyboard, so it takes it once.
    focused_for: String,
}

/// An attachment's name as its chip shows it: at most 18 characters, the
/// extension kept ("IMG_8117.png", "a-very-long-na….pdf").
fn chip_name(name: &str) -> String {
    const MAX: usize = 18;
    if name.chars().count() <= MAX {
        return name.to_owned();
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) if !s.is_empty() && e.chars().count() <= 5 => (s, format!(".{e}")),
        _ => (name, String::new()),
    };
    let keep = MAX.saturating_sub(ext.chars().count() + 1).max(4);
    format!("{}…{ext}", stem.chars().take(keep).collect::<String>())
}

/// A file attached to the message being written.
#[derive(Clone, Default)]
struct Attached {
    name: String,
    /// Where it landed, once uploaded.
    path: Option<String>,
    error: Option<String>,
    /// An image's thumbnail (a screenshot, a paste): shown in its chip and,
    /// once sent, under the person's bubble.
    thumb: Option<egui::TextureHandle>,
    /// The words of a large paste (attach_text): its chip previews them, and
    /// they go in the message itself if the file could not be uploaded.
    text: Option<Arc<str>>,
}

impl Attached {
    /// Still on its way up.
    fn uploading(&self) -> bool {
        self.path.is_none() && self.error.is_none()
    }
    /// Has something to send: a file that landed, or a paste's own words.
    fn ready(&self) -> bool {
        self.path.is_some() || (self.error.is_some() && self.text.is_some())
    }
}

/// A paste bigger than this becomes a file beside the message (attach_text)
/// instead of going in the box, which lays out all its text every frame: a
/// long ChatGPT answer froze Cove (operator, 2026-12-27).
const PASTE_TEXT_LIMIT: usize = 10 * 1024;

/// The most the box itself draws. A draft kept from before the rule above, or
/// a long message put back in the box, becomes a file too.
const BOX_TEXT_LIMIT: usize = 40 * 1024;

/// The most of one sent message its bubble draws until asked for all of it.
const BUBBLE_TEXT_LIMIT: usize = 6 * 1024;

/// The start of `t`, at most `max` bytes, cut between characters.
fn head_of(t: &str, max: usize) -> &str {
    let mut n = max.min(t.len());
    while !t.is_char_boundary(n) {
        n -= 1;
    }
    &t[..n]
}

/// Take the large pastes out of this frame's events, so the box never sees them.
fn large_pastes(events: &mut Vec<egui::Event>) -> Vec<String> {
    let mut out = Vec::new();
    events.retain_mut(|e| match e {
        egui::Event::Paste(t) if t.len() > PASTE_TEXT_LIMIT => {
            out.push(std::mem::take(t));
            false
        }
        _ => true,
    });
    out
}

/// What the agent is told about the files attached to a message, after what
/// the person wrote (and before the console's tail, which shown_prompt cuts).
fn with_attachments(prompt: &str, paths: &[String]) -> String {
    if paths.is_empty() {
        return prompt.to_owned();
    }
    let list: String = paths.iter().map(|p| format!("\n- {p}")).collect();
    format!("{prompt}\n\nAttached to this message (uploaded into the domain's supporting_docs/) - read them before you answer; an image is a screenshot of what I mean, so look at it (Read shows images):{list}")
}

/// The model and mode a new agent session starts on, as the person chose
/// them in setup or Settings (setup.rs Prefs::apply); "" leaves the model to
/// `default_model`'s order.
static DEFAULTS: std::sync::Mutex<(String, String)> = std::sync::Mutex::new((String::new(), String::new()));

/// A model the picker can name: a provider's, one on the model server, or an agent.
fn known(model: &str) -> bool {
    models::known(model) || (model.starts_with("local:") && model.len() > "local:".len()) || crate::project::agents::parse(model).is_some()
}

pub fn set_defaults(model: &str, mode: &str) {
    let mut d = DEFAULTS.lock().unwrap();
    if model.is_empty() || known(model) {
        d.0 = model.to_owned();
    }
    if mode.is_empty() || MODES.iter().any(|(m, _, _)| *m == mode) {
        d.1 = mode.to_owned();
    }
}

/// The model a new thread starts on (operator, 2026-12-07: "internal models
/// come first, then anything they have set up, then paid models with their
/// setup - users can decide which is the standard default across sites"):
///   1. the default the person chose (setup, Settings), on every site;
///   2. the deployment's own model server, its first model;
///   3. what they have connected: their Claude (models::FIRST).
/// Cove credit, the paid third step, was removed the same day ("we can
/// remove cove credit from the codebase given we have a local model set up").
pub(crate) fn default_model() -> String {
    let chosen = Some(DEFAULTS.lock().unwrap().0.clone()).filter(|m| usable(m, NO_LOCAL.load(Ordering::Relaxed))).unwrap_or_default();
    let internal = LOCAL.lock().unwrap().1.as_ref().and_then(|v| v.models.first().map(|id| format!("local:{id}")));
    pick_default(&chosen, internal)
}

fn pick_default(chosen: &str, internal: Option<String>) -> String {
    if !chosen.is_empty() {
        return chosen.to_owned();
    }
    internal.unwrap_or_else(|| models::FIRST.into())
}

/// What a person is told about the internal models (operator, 2026-12-11):
/// Claude's, Bedrock's and ChatGPT's larger models are more capable, and the
/// harness around ndexr's own is still being built, so credentials are the
/// smooth path for now. Said in the agent pane while a thread runs on an
/// internal model, and on the AI providers page (setup and Settings).
pub const INTERNAL_NOTE: (&str, &str, &str) = (
    "The default model is ndexr's own, and it is not ready for every task yet",
    "Larger models from Claude, Amazon Bedrock and ChatGPT are more capable, and we are still building a better harness for ours. Add your credentials for one of them for the smoothest experience.",
    "On ndexr's own model. Your Claude, Bedrock or ChatGPT model does more: pick it in the model menu below.",
);

/// Set by the app each frame: the person has their own Claude, OpenAI or
/// AWS sign-in, so the short line stands in for the card.
pub const HAS_CREDENTIALS: &str = "cove-has-credentials";

/// Asks the app to open Credentials (app.rs takes it each frame).
pub const WANT_CREDENTIALS: &str = "cove-want-credentials";

/// The note as a card, with a button to add credentials; `hide` adds
/// "Not now". True when Not now was clicked. With credentials of their own,
/// the one line instead.
pub fn internal_note(ui: &mut egui::Ui, hide: bool) -> bool {
    if ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::new(HAS_CREDENTIALS))).unwrap_or(false) {
        ui.add(egui::Label::new(RichText::new(INTERNAL_NOTE.2).size(12.5).color(theme::text())).wrap());
        return false;
    }
    let mut hidden = false;
    egui::Frame::new().fill(theme::surface()).stroke(egui::Stroke::new(1.0, theme::amber())).corner_radius(8.0).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.add(egui::Label::new(RichText::new(format!("! {}", INTERNAL_NOTE.0)).size(13.5).strong().color(theme::text_strong())).wrap());
        ui.add(egui::Label::new(RichText::new(INTERNAL_NOTE.1).size(13.0).color(theme::text())).wrap());
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            if ui.add(theme::primary_button("Add credentials")).clicked() {
                ui.ctx().data_mut(|d| d.insert_temp(egui::Id::new(WANT_CREDENTIALS), true));
            }
            if hide && ui.button("Not now").clicked() {
                hidden = true;
            }
        });
    });
    hidden
}

/// The model menu for a default (setup and Settings): "Automatic" - the
/// order above - and every model the picker offers.
pub fn default_model_menu(ui: &mut egui::Ui, model: &mut String) {
    ui.selectable_value(model, String::new(), RichText::new("Automatic · internal models first, then yours").strong().color(theme::text_strong()));
    ui.separator();
    model_menu(ui, model);
}

/// The default's name, for its menu's button.
pub fn model_name(model: &str) -> String {
    if model.is_empty() {
        return "Automatic · internal models first".to_owned();
    }
    models::label(model, &offered()).or_else(|| local_label(model)).unwrap_or_else(|| model.to_owned())
}

/// Ask for the model server's list from anywhere that draws (setup's default
/// menu, the agent pane).
pub fn want_local(backend: &Backend, ctx: &egui::Context) {
    refresh_local(backend, ctx);
    refresh_offered(backend, ctx);
}

/// The model server lists a model this person can run.
pub fn has_internal() -> bool {
    LOCAL.lock().unwrap().1.as_ref().is_some_and(|v| !v.models.is_empty())
}

fn default_mode() -> &'static str {
    let d = DEFAULTS.lock().unwrap();
    MODES.iter().find(|(m, _, _)| *m == d.1).map_or(MODES[0].0, |(m, _, _)| *m)
}

impl Default for AgentPane {
    fn default() -> Self {
        AgentPane {
            st: Default::default(),
            parked: HashMap::new(),
            console_tail: String::new(),
            open_reports: HashSet::new(),
            own_answer: HashMap::new(),
            input: String::new(),
            model: default_model(),
            mode: default_mode(),
            asked: f64::NEG_INFINITY,
            sent: 0,
            share_console: true,
            carry: None,
            auto_run: Default::default(),
            ran_by_hand: None,
            split: false,
            composer_h: 120.0,
            reveal: HashMap::new(),
            open_tools: HashSet::new(),
            mic: Default::default(),
            draft_for: String::new(),
            draft_saved: String::new(),
            spoken: Vec::new(),
            big: false,
            listen: None,
            listen_clicked: false,
            listen_secs: 60,
            listen_left: None,
            paste_err: None,
            paste_err_at: 0.0,
            last_sent: (String::new(), 0.0),
            dup_note: None,
            scope: None,
            scope_pick: None,
            exec_folded: false,
            thread_folded: false,
            want_new_thread: false,
            want_threads: false,
            quiet: Default::default(),
            past: Arc::default(),
            short_pane: false,
            thread_rect: egui::Rect::NOTHING,
            thread_off: 0.0,
            go_turn: None,
            stop_turn: None,
            turn_ends: Default::default(),
            jump_bottom: true,
            drawn_frame: 0,
            had_turns: false,
            know: Default::default(),
            show_know: None,
            open: Vec::new(),
            attached: Default::default(),
            scope_label: None,
            focus: 0,
            focus_file: None,
            focus_folder: String::new(),
            wants_save: false,
            focused_for: String::new(),
        }
    }
}

/// How far back Recap can look (operator, 2026-11-23: "1 hr, 3 hr, 6 hr,
/// 12 hr, 24 hr").
const RECAP_HOURS: [u32; 5] = [1, 3, 6, 12, 24];

/// What Recap asks: of every domain (Exec, `host` None) or of one site, from
/// what the machines recorded, as an executive summary - prose, never a
/// list of commits or request numbers.
pub(crate) fn recap_prompt(hours: u32, host: Option<&str>) -> String {
    let span = if hours == 1 { "hour".to_owned() } else { format!("{hours} hours") };
    let (what, each) = match host {
        None => ("across all of my domains".to_owned(), "each domain's git history and uncommitted changes"),
        Some(h) => (format!("of {h}"), "its git history and uncommitted changes"),
    };
    let named = if host.is_none() { ", with the domain named where it helps" } else { "" };
    format!("Recap the last {span} {what}. Read what actually happened in that time - {each}, agent runs and how they ended, builds, releases and deploys, failures and errors - not what anyone said they did. Write it as an executive summary: what changed and why, what it was for, what is broken or waiting on someone, and the next steps. Prose grouped by what matters{named}; not a list of commits, files or request numbers. Say plainly if nothing happened.")
}

impl AgentPane {
    /// The Exec tab's pane: the person's executive agent over every domain
    /// they own (operator, 2026-10-15), kept apart from the Agents tab's.
    pub fn exec() -> Self {
        AgentPane { scope_label: Some("all sites".to_owned()), ..Default::default() }
    }

    /// What the running turns have written or edited so far, oldest first,
    /// and the file the newest step is on when that step is an edit: Files
    /// marks them as they happen (request #165).
    pub fn changing(&self) -> (Vec<String>, Option<String>) {
        let s = self.st.lock().unwrap();
        let (mut all, mut now) = (Vec::new(), None);
        for t in s.turns.iter().filter(|t| !t.done && s.live.contains_key(&t.id)) {
            for f in provenance(&t.events).changed {
                if !all.contains(&f) {
                    all.push(f);
                }
            }
            now = t.events.iter().rev().find(|e| e.kind == "tool").and_then(|e| edit_target(&e.text)).map(str::to_owned).or(now);
        }
        (all, now)
    }

    /// Which pane a widget id belongs to.
    fn ns(&self) -> &'static str {
        if self.scope_label.is_some() { "exec" } else { "domain" }
    }

    /// A run is starting or streaming (the tab's light).
    pub fn busy(&self) -> bool {
        let s = self.st.lock().unwrap();
        s.starting > 0 || !s.live.is_empty()
    }

    /// What a run going now is doing, in a few words, for the folded pane:
    /// "editing r/home.r", "working · Bash", "thinking…", "starting…".
    fn doing(&self) -> Option<String> {
        let s = self.st.lock().unwrap();
        if s.live.is_empty() {
            return (s.starting > 0).then(|| "starting…".to_owned());
        }
        let t = s.turns.iter().rev().find(|t| !t.done && s.live.contains_key(&t.id))?;
        Some(running::doing(&t.events))
    }

    /// The count of agents running, which opens the list of them. A click on
    /// one brings the thread back if it was put away and goes to that run.
    fn running_menu(&mut self, ui: &mut egui::Ui, word: &str) {
        let rows = {
            let s = self.st.lock().unwrap();
            running::rows(&s.turns, &s.live)
        };
        match running::menu(ui, word, &rows) {
            Some(running::Act::Go(id)) => {
                self.thread_folded = false;
                self.go_turn = Some(id);
                ui.ctx().request_repaint();
            }
            Some(running::Act::Stop(id)) => self.stop_turn = Some(id),
            None => {}
        }
    }

    /// Type `text` into the prompt for the person to read and send.
    pub fn prefill(&mut self, text: &str) {
        self.input = text.to_owned();
    }

    /// A parked thread's history asked again, with what is on screen left
    /// as it is until the answer replaces it (no "loading the thread…").
    fn refresh(&self, backend: &Backend, ctx: &egui::Context, domain: &str) {
        let st = self.st.clone();
        let d = domain.to_owned();
        backend.query(Query::AgentHistory { domain: d.clone() }, ctx, move |r: Result<Vec<AgentTurn>, String>| {
            let mut s = st.lock().unwrap();
            if s.loaded_for != d || !s.live.is_empty() {
                return;
            }
            if let Ok(turns) = r {
                let waiting: Vec<AgentTurn> = s.turns.iter().filter(|t| t.id.starts_with('+') && !t.done).cloned().collect();
                s.turns = turns.into_iter().filter(|t| t.done || t.id.is_empty()).collect();
                s.turns.extend(waiting);
            }
        });
    }

    fn load(&mut self, backend: &Backend, ctx: &egui::Context, domain: &str) {
        let now = ctx.input(|i| i.time);
        // The thread being left is parked; one parked for `domain` comes
        // back as it was. Callbacks still out write into the state they were
        // made for, parked or not, so nothing lands in the wrong thread.
        let leaving = self.st.lock().unwrap().loaded_for.clone();
        if !leaving.is_empty() && leaving != domain {
            let back = self.parked.remove(domain);
            let old = std::mem::replace(&mut self.st, back.as_ref().map(|(st, _)| st.clone()).unwrap_or_default());
            self.parked.insert(leaving, (old, now));
            // Kept within THREADS_KEEP: the longest-parked with no run going goes.
            while self.parked.len() > THREADS_KEEP {
                let idle = self.parked.iter().filter(|(_, (st, _))| st.lock().unwrap().live.is_empty()).min_by(|a, b| a.1 .1.total_cmp(&b.1 .1)).map(|(k, _)| k.clone());
                match idle {
                    Some(k) => self.parked.remove(&k),
                    None => break,
                };
            }
            if let Some((_, left_at)) = back {
                // Its runs pick up from their offsets (poll). Away a while
                // with nothing running: its history is asked again behind
                // what is shown, for turns made elsewhere meanwhile.
                let quiet = {
                    let mut s = self.st.lock().unwrap();
                    (s.behind, s.queue_at) = (true, 0.0);
                    s.live.is_empty()
                };
                if quiet && now - left_at > 30.0 {
                    self.refresh(backend, ctx, domain);
                }
                return;
            }
        }
        {
            let mut s = self.st.lock().unwrap();
            // Asked again after a restart: not before its time, and what is on
            // screen - the thread, messages waiting to go - stays.
            let again = s.retry_for == domain;
            if again && now < s.retry_at {
                return;
            }
            let (turns, resend) = if again { (std::mem::take(&mut s.turns), std::mem::take(&mut s.resend)) } else { Default::default() };
            // Sent just before the window closed, and maybe never heard.
            let adding = serde_json::from_str(&crate::ui::agent::drafts::load(&adding_key(domain))).unwrap_or_default();
            *s = State { loaded_for: domain.to_owned(), loading: true, asked_at: now, adding, ..Default::default() };
            if again {
                s.turns = turns;
                s.resend = resend;
            }
        }
        let st = self.st.clone();
        let d = domain.to_owned();
        backend.query(Query::AgentHistory { domain: d.clone() }, ctx, move |r: Result<Vec<AgentTurn>, String>| {
            let mut s = st.lock().unwrap();
            if s.loaded_for != d {
                return;
            }
            match r {
                Err(e) if restarting(&e) => {
                    s.loaded_for.clear();
                    s.retry_for = d.clone();
                    s.retry_at = now + 3.0;
                    return;
                }
                _ => {}
            }
            s.loading = false;
            s.retry_for.clear();
            match r {
                Ok(mut turns) => {
                    // Turns still running (here a moment ago, the in-app chat,
                    // exec): follow each from the start of its stream.
                    for t in turns.iter_mut().filter(|t| !t.done && !t.id.is_empty()) {
                        s.live.insert(t.id.clone(), 0);
                        t.events.clear();
                    }
                    // Sent here and not answered yet (a restart in between):
                    // they stay, after the thread.
                    let waiting: Vec<AgentTurn> = s.turns.iter().filter(|t| t.id.starts_with('+') && !t.done).cloned().collect();
                    s.turns = turns;
                    s.turns.extend(waiting);
                }
                Err(e) => s.turns = vec![AgentTurn { events: vec![AgentEvent { kind: "error".into(), text: e }], done: true, ..Default::default() }],
            }
        });
    }

    fn poll(&mut self, backend: &Backend, ctx: &egui::Context) {
        let due: Vec<(String, u64)> = {
            let s = self.st.lock().unwrap();
            if s.live.is_empty() {
                return;
            }
            s.live.iter().filter(|(id, _)| !s.polling.contains(*id)).map(|(id, o)| (id.clone(), *o)).collect()
        };
        let now = ctx.input(|i| i.time);
        ctx.request_repaint_after(std::time::Duration::from_millis(700));
        if now - self.asked < 0.7 {
            return;
        }
        self.asked = now;
        for (id, offset) in due {
            self.poll_one(backend, ctx, id, offset);
        }
    }

    fn poll_one(&self, backend: &Backend, ctx: &egui::Context, id: String, offset: u64) {
        self.st.lock().unwrap().polling.insert(id.clone());
        let (st, auto) = (self.st.clone(), self.auto_run.clone());
        backend.query(Query::AgentPoll { id: id.clone(), offset }, ctx, move |r: Result<AgentChunk, String>| {
            let mut s = st.lock().unwrap();
            s.polling.remove(&id);
            let Ok(c) = r else { return };
            match s.live.get_mut(&id) {
                Some(o) => *o = c.offset,
                None => return,
            }
            if let Some(cost) = c.cost {
                s.costs.insert(id.clone(), cost);
            }
            if c.subscription {
                s.subs.insert(id.clone());
            }
            if auto.load(Ordering::Relaxed) {
                for e in c.events.iter().filter(|e| e.kind == "text") {
                    for (l, code) in runnable(&e.text) {
                        if let Some(l) = l.filter(|_| !code.trim().is_empty()) {
                            s.outbox.push((l, code));
                        }
                    }
                }
            }
            if let Some(t) = s.turns.iter_mut().rev().find(|t| t.id == id) {
                t.events.extend(c.events);
                t.done = c.done;
            }
            if c.done {
                s.live.remove(&id);
                if crate::ui::agent::voice::speak::on() {
                    s.to_speak.push(id.clone());
                }
            }
        });
    }

    /// Send `text` as a message of its own, leaving what is typed and attached
    /// in the box for later (Go's Listen, ide.rs go_agent); on `model` for
    /// this one turn when given (Listen's Presenting
    /// pace runs on Sonnet); the picker keeps the person's own choice.
    pub fn say_on(&mut self, backend: &Backend, ctx: &egui::Context, domain: &str, text: &str, console_tail: &str, model: Option<&str>) {
        let typed = std::mem::replace(&mut self.input, text.to_owned());
        let files = std::mem::take(&mut *self.attached.lock().unwrap());
        let mine = model.map(|m| std::mem::replace(&mut self.model, m.to_owned()));
        let dictated = std::mem::take(&mut self.spoken);
        self.send(backend, ctx, domain, console_tail);
        self.spoken = dictated;
        if let Some(m) = mine {
            self.model = m;
        }
        self.input = typed;
        *self.attached.lock().unwrap() = files;
    }

    /// The model this pane's turns run on.
    pub fn model(&self) -> &str {
        &self.model
    }

    /// The mode pill is on Presenting.
    pub fn presenting(&self) -> bool {
        self.mode == "present"
    }

    /// Put `text` in the message box, after anything already typed.
    pub fn add_to_input(&mut self, text: &str) {
        if !self.input.trim().is_empty() {
            self.input.push_str("\n\n");
        }
        self.input.push_str(text.trim());
    }

    fn send(&mut self, backend: &Backend, ctx: &egui::Context, domain: &str, console_tail: &str) {
        // The words stay in the box: nothing would run them.
        if let Some(why) = local_paused().filter(|_| self.model.starts_with("local:")) {
            self.dup_note = Some(crate::api::models_disabled(&why));
            return;
        }
        let typed = std::mem::take(&mut self.input).trim().to_owned();
        let files: Vec<Attached> = std::mem::take(&mut *self.attached.lock().unwrap());
        let paths: Vec<String> = files.iter().filter_map(|f| f.path.clone()).collect();
        let shots: Vec<(String, egui::TextureHandle)> = files.iter().filter_map(|f| Some((f.path.clone()?, f.thumb.clone()?))).collect();
        // A paste that could not be uploaded goes in the message itself.
        let texts: Vec<&str> = files.iter().filter(|f| f.path.is_none()).filter_map(|f| f.text.as_deref()).collect();
        if typed.is_empty() && paths.is_empty() && texts.is_empty() {
            return;
        }
        let typed = match typed.is_empty() {
            true if files.iter().all(|f| f.text.is_some()) => "Here is some text I pasted.".to_owned(),
            true => "Here are some files for this domain.".to_owned(),
            false => typed,
        };
        // The same words and files again soon after the first: already on its
        // way, so it is not run twice. Resend carries no files of its own, so
        // it is never held to the longer time.
        let now = crate::ui::software::now_secs() as f64;
        let with_files = !paths.is_empty() || !texts.is_empty();
        let said = format!("{}{}", with_attachments(&typed, &paths), texts.concat());
        if is_repeat(&self.last_sent, &said, with_files, now) {
            self.dup_note = Some(if with_files {
                "Already sent with the same files - not sent twice. Press Resend under that message to run it again.".into()
            } else {
                "Sent a moment ago and already running - not sent twice. Change a word to send it again.".into()
            });
            return;
        }
        self.dup_note = None;
        self.last_sent = (said, now);
        // What the mic dictated into the box goes tagged, with a note first,
        // so the agent reads dictation as dictation (spoken.rs). The pieces
        // are spent: the next message starts typed.
        let typed = crate::ui::agent::spoken::mark(&typed, &std::mem::take(&mut self.spoken));
        let names: Vec<&str> = paths.iter().map(|p| p.rsplit('/').next().unwrap_or(p)).collect();
        let mut prompt = with_attachments(&crate::ui::agent::spoken::for_agent(&typed), &paths);
        if !texts.is_empty() {
            let text_list: String = texts.iter().enumerate().map(|(i, t)| {
                format!("\n\n--- Text Attachment {} ---\n\n{t}", i + 1)
            }).collect();
            prompt = format!("{prompt}{text_list}");
        }
        let prompt = if self.share_console && !console_tail.trim().is_empty() { with_console(&prompt, console_tail) } else { prompt };
        // The bubble shows what was typed and the files' names.
        let shown = if names.is_empty() { typed } else { format!("{typed}\n\nAttached: {}", names.join(", ")) };
        self.sent += 1;
        let key = format!("+{}", self.sent);
        {
            let mut s = self.st.lock().unwrap();
            s.turns.push(AgentTurn { id: key.clone(), prompt: shown, at: crate::ui::software::now_secs(), ..Default::default() });
            s.starting += 1;
            if !shots.is_empty() {
                s.shots.insert(key.clone(), shots);
            }
        }
        let st = self.st.clone();
        let (prompt, model, mode, cwd) = self.dress(domain, prompt);
        // A saved thread brought back goes with this turn, once.
        let (prompt, fresh) = match self.carry.take() {
            Some(c) => (crate::project::agent_keep::carried(&c.text, &c.from, c.as_it_was, &prompt), c.as_it_was),
            None => (prompt, false),
        };
        // Learn hears the turn's mode, never its words (learn.rs).
        let how = match mode.as_str() {
            "build" | "present" | "manual" => "auto",
            m => m,
        };
        crate::ui::learn::event("agent.turn", domain, how, "");
        dispatch(st, backend, ctx, key, Query::AgentRun { domain: domain.to_owned(), prompt, model, cwd, mode: Some(mode), fresh });
    }

    /// `prompt` as the pane's settings send it: the model, the mode, and the
    /// file or folder it is about.
    fn dress(&mut self, domain: &str, prompt: String) -> (String, String, String, Option<String>) {
        // Presenting runs as Auto on Sonnet, its instruction first (Listen's
        // Presenting pieces carry it already).
        let (prompt, model, mode) = if self.presenting() {
            let prompt = if prompt.starts_with("(Presenting") { prompt } else { format!("{PRESENTING}\n\n{prompt}") };
            (prompt, crate::ui::agent::voice::present_model(&self.model), "build".to_owned())
        } else {
            (prompt, self.model.clone(), self.mode.to_owned())
        };
        // About a file or a folder (the Focus menu): narrowed as Files' asks
        // were - the prompt says what may change, the run starts there.
        let site = self.scope_label.is_none() || self.scope.as_ref().is_none_or(|sc| !sc.exec_on);
        let (prompt, cwd) = match (self.focus, &self.focus_file) {
            (1, Some(f)) if site => {
                self.wants_save = true;
                (ask_prompt(domain, Some(f), &self.focus_folder, 0, &prompt), Some(folder_of(f).to_owned()))
            }
            (2, _) if site && !self.focus_folder.is_empty() => (ask_prompt(domain, None, &self.focus_folder, 1, &prompt), Some(self.focus_folder.clone())),
            _ => (prompt, None),
        };
        (prompt, model, mode, cwd)
    }

    /// Put `typed` in line behind the run going: the server keeps it from
    /// here on (host/queue.rs), and this window until the server says so.
    fn enqueue(&mut self, ctx: &egui::Context, domain: &str, console_tail: &str, typed: String) {
        let words = crate::api::QUEUE_ASK.to_owned();
        let words = if self.share_console && !console_tail.trim().is_empty() { with_console(&words, console_tail) } else { words };
        let (wrap, model, mode, cwd) = self.dress(domain, words);
        self.sent += 1;
        let id = format!("{}-{}-{:x}", crate::ui::software::now_secs(), self.sent, ctx.input(|i| (i.time * 1e6) as u64));
        let mut s = self.st.lock().unwrap();
        s.adding.push((crate::api::QueueAsk { id, text: typed, wrap, model, cwd, mode: Some(mode) }, 0.0));
        keep_adding(domain, &s.adding);
    }

    /// The queue as the server has it: messages on their way sent, the list
    /// asked for while anything waits, and a turn the server started shown.
    fn poll_queue(&mut self, backend: &Backend, ctx: &egui::Context, domain: &str) {
        let now = ctx.input(|i| i.time);
        let (due, look, behind, back, pick) = {
            let mut s = self.st.lock().unwrap();
            if s.loaded_for != domain || s.loading {
                return;
            }
            let mut due = Vec::new();
            for (a, at) in s.adding.iter_mut().filter(|(_, at)| *at <= now) {
                *at = now + 30.0;
                due.push(a.clone());
            }
            let every = if s.queue.is_empty() { 20.0 } else { 2.0 };
            let look = !s.queue_out && (s.queue_at == 0.0 || now - s.queue_at >= every);
            if look {
                (s.queue_out, s.queue_at) = (true, now.max(0.001));
            }
            if !s.queue.is_empty() || !s.adding.is_empty() {
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
            }
            // Not while a turn sent from here has no run id: it would show twice.
            let behind = s.behind && s.starting == 0;
            if behind {
                s.behind = false;
            }
            (due, look, behind, s.refused.take(), s.pick_out.take())
        };
        if let Some(p) = pick {
            self.queue_op(backend, ctx, domain, "pick", String::new(), Some(crate::api::QueueAsk { model: p.model, mode: Some(p.mode), ..Default::default() }));
        }
        if let Some((words, why)) = back {
            self.add_to_input(&words);
            self.dup_note = Some(why);
        }
        for a in due {
            self.queue_op(backend, ctx, domain, "add", a.id.clone(), Some(a));
        }
        if look {
            self.queue_op(backend, ctx, domain, "list", String::new(), None);
        }
        if behind {
            self.catch_up(backend, ctx, domain);
        }
    }

    fn queue_op(&self, backend: &Backend, ctx: &egui::Context, domain: &str, op: &str, id: String, ask: Option<crate::api::QueueAsk>) {
        let (st, d, now) = (self.st.clone(), domain.to_owned(), ctx.input(|i| i.time));
        let list = op == "list";
        let words = ask.as_ref().filter(|_| op == "add").map(|a| a.text.clone());
        let picked = st.lock().unwrap().pick_n;
        backend.query(Query::AgentQueue { domain: d.clone(), op: op.to_owned(), id: id.clone(), ask }, ctx, move |r: Result<crate::api::QueueView, String>| {
            let mut s = st.lock().unwrap();
            if list {
                s.queue_out = false;
            }
            match r {
                Ok(v) => {
                    if words.is_some() {
                        s.adding.retain(|(a, _)| a.id != id);
                        keep_adding(&d, &s.adding);
                        // It may have been started within the same second.
                        s.queue_at = 0.0;
                    }
                    // One gone has started, or was dropped: the thread says.
                    if s.queue.iter().any(|q| !v.asks.iter().any(|a| a.id == q.id)) || words.is_some() && !v.asks.iter().any(|a| a.id == id) {
                        s.behind = true;
                    }
                    s.queue = v.asks;
                    s.picked_there(v.pick, picked);
                }
                Err(e) => {
                    let Some(words) = words else { return };
                    if restarting(&e) {
                        s.adding.iter_mut().filter(|(a, _)| a.id == id).for_each(|(_, at)| *at = now + 3.0);
                    } else {
                        s.adding.retain(|(a, _)| a.id != id);
                        keep_adding(&d, &s.adding);
                        s.refused = Some((words, e));
                    }
                }
            }
        });
    }

    /// Turns in the thread that this window did not start, added to what is
    /// shown; one still going is followed.
    fn catch_up(&self, backend: &Backend, ctx: &egui::Context, domain: &str) {
        let (st, d) = (self.st.clone(), domain.to_owned());
        backend.query(Query::AgentHistory { domain: d.clone() }, ctx, move |r: Result<Vec<AgentTurn>, String>| {
            let mut s = st.lock().unwrap();
            if s.loaded_for != d {
                return;
            }
            let Ok(turns) = r else {
                s.behind = true;
                return;
            };
            if s.starting > 0 {
                s.behind = true;
                return;
            }
            for mut t in turns {
                if t.id.is_empty() || s.turns.iter().any(|x| x.id == t.id) {
                    continue;
                }
                if !t.done {
                    s.live.insert(t.id.clone(), 0);
                    t.events.clear();
                }
                s.turns.push(t);
            }
        });
    }

    /// Start a thread that knows nothing of the last: the old one is kept
    /// (Threads lists it) and this pane starts empty. A run going blocks it.
    fn new_thread(&mut self, backend: &Backend, ctx: &egui::Context, domain: &str) {
        if self.busy() {
            return;
        }
        let st = self.st.clone();
        let (past, d) = (self.past.clone(), domain.to_owned());
        backend.query(Query::AgentThreads { domain: d.clone(), op: "new".into(), id: String::new() }, ctx, move |r: Result<crate::api::ThreadsView, String>| match r {
            Ok(v) => {
                let mut s = st.lock().unwrap();
                if s.loaded_for == d {
                    s.turns.clear();
                }
                past.lock().unwrap().list = v.threads;
            }
            Err(e) => past.lock().unwrap().error = e,
        });
        self.carry = None;
    }

    fn thread_actions(&mut self, backend: &Backend, ctx: &egui::Context, domain: &str) {
        // Asked while a turn is still stopping: kept until it has, not dropped.
        if self.want_new_thread && !self.busy() {
            self.want_new_thread = false;
            self.new_thread(backend, ctx, domain);
        }
        if std::mem::take(&mut self.want_threads) {
            let mut p = self.past.lock().unwrap();
            p.open = !p.open;
            p.reading = None;
            p.error.clear();
            if p.open {
                p.loading = true;
                drop(p);
                let past = self.past.clone();
                backend.query(Query::AgentThreads { domain: domain.to_owned(), op: "list".into(), id: String::new() }, ctx, move |r: Result<crate::api::ThreadsView, String>| {
                    let mut p = past.lock().unwrap();
                    p.loading = false;
                    match r {
                        Ok(v) => p.list = v.threads,
                        Err(e) => p.error = e,
                    }
                });
            }
        }
        if !self.past.lock().unwrap().open {
            return;
        }
        let (mut close, mut read, mut carry_on) = (false, None::<crate::api::ThreadInfo>, false);
        egui::Window::new("Threads").collapsible(false).default_size([460.0, 420.0]).show(ctx, |ui| {
            let p = self.past.lock().unwrap();
            if !p.error.is_empty() {
                ui.label(RichText::new(&p.error).color(theme::text_strong()));
            }
            if let Some((info, turns)) = &p.reading {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&info.title).strong().color(theme::text_strong()));
                    if ui.button("Continue this one").on_hover_text("start a new thread that carries this one as it was").clicked() {
                        carry_on = true;
                    }
                });
                let md = crate::project::agent_keep::markdown(&crate::project::agent_keep::compact(domain, turns, 0));
                egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                    crate::ui::kit::md::show(ui, &md, 13.0, &mut Vec::new());
                });
            } else if p.loading {
                ui.label("loading the threads…");
            } else if p.list.is_empty() {
                ui.label("No threads yet.");
            } else {
                egui::ScrollArea::vertical().max_height(340.0).show(ui, |ui| {
                    for t in &p.list {
                        let when = if t.at > 0 { sent_at(t.at, crate::ui::software::now_secs()).0 } else { String::new() };
                        let word = if t.current { "this one" } else { "" };
                        let line = format!("{}  ·  {} turns  ·  {}  {}", t.title, t.turns, when, word);
                        if ui.selectable_label(t.current, line).clicked() {
                            read = Some(t.clone());
                        }
                    }
                });
            }
            drop(p);
            ui.separator();
            if ui.button("Close").clicked() {
                close = true;
            }
        });
        if let Some(t) = read {
            let past = self.past.clone();
            let info = t.clone();
            backend.query(Query::AgentThreads { domain: domain.to_owned(), op: "open".into(), id: t.id }, ctx, move |r: Result<crate::api::ThreadsView, String>| {
                let mut p = past.lock().unwrap();
                match r {
                    Ok(v) => p.reading = Some((info, v.turns)),
                    Err(e) => p.error = e,
                }
            });
        }
        if carry_on {
            let reading = self.past.lock().unwrap().reading.take();
            if let Some((info, turns)) = reading {
                let text = crate::project::agent_keep::markdown(&crate::project::agent_keep::compact(domain, &turns, 0));
                self.new_thread(backend, ctx, domain);
                self.carry = Some(Carry { text, from: format!("the thread \"{}\"", info.title), as_it_was: true });
                close = true;
            }
        }
        if close {
            self.past.lock().unwrap().open = false;
        }
    }

    /// The thread being brought back, over the box: where it is from, how it
    /// is given (as the agent was then, or on top of now), and ✕ to drop it.
    fn carry_chip(&mut self, ui: &mut egui::Ui) {
        let Some(c) = self.carry.as_mut() else { return };
        let mut drop = false;
        egui::Frame::new().fill(theme::primary().gamma_multiply(0.10)).stroke(egui::Stroke::new(1.0, theme::primary().gamma_multiply(0.5))).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(format!("The next turn carries the agent's thread saved with {}", c.from)).size(12.5).color(theme::text_strong()));
                let items = [
                    ("As it was".to_owned(), "a fresh session that knows that saved thread and nothing since".to_owned(), c.as_it_was, true),
                    ("On top of now".to_owned(), "the agent keeps what it knows now and is given the saved thread too".to_owned(), !c.as_it_was, true),
                ];
                if let Some(i) = segmented(ui, false, &items) {
                    c.as_it_was = i == 0;
                }
                if ui.add(egui::Button::new(RichText::new("✕").size(12.0)).frame(false)).on_hover_text("don't carry it").clicked() {
                    drop = true;
                }
            });
        });
        if drop {
            self.carry = None;
        }
    }
}

/// Ask for a turn's run; asked again, quietly, if Cove is restarting.
fn dispatch(st: Arc<Mutex<State>>, backend: &Backend, ctx: &egui::Context, key: String, q: Query) {
    let now = ctx.input(|i| i.time);
    let again = q.clone();
    {
        backend.query(q, ctx, move |r: Result<String, String>| {
            let mut s = st.lock().unwrap();
            if let Err(e) = &r {
                if restarting(e) {
                    s.resend.push((key, again, now + LOOK_SECS));
                    return;
                }
            }
            match r {
                Ok(id) => given(&mut s, &key, id),
                Err(e) => {
                    s.starting = s.starting.saturating_sub(1);
                    if let Some(t) = s.turns.iter_mut().find(|t| t.id == key) {
                        t.events.push(AgentEvent { kind: "error".into(), text: e });
                        t.done = true;
                    }
                }
            }
        });
    }

}

/// The turn sent from here as `key` is run `id`.
fn given(s: &mut State, key: &str, id: String) {
    s.starting = s.starting.saturating_sub(1);
    s.aliases.insert(key.to_owned(), id.clone());
    if let Some(v) = s.shots.remove(key) {
        s.shots.insert(id.clone(), v);
    }
    // The thread, read again meanwhile, may show and follow it already.
    if s.turns.iter().any(|t| t.id == id) {
        s.turns.retain(|t| t.id != key);
        return;
    }
    if let Some(t) = s.turns.iter_mut().find(|t| t.id == key) {
        t.id = id.clone();
    }
    s.live.insert(id, 0);
}

/// A turn whose answer was lost (a session replaced by a release while the
/// run was starting): followed if the thread has its run, asked for again only
/// if it has not. It was asked again unseen, and could run twice.
fn ask_again(st: Arc<Mutex<State>>, backend: &Backend, ctx: &egui::Context, key: String, q: Query) {
    let (domain, prompt) = match &q {
        Query::AgentRun { domain, prompt, .. } => (domain.clone(), prompt.clone()),
        _ => Default::default(),
    };
    let (b, c, now) = (backend.clone(), ctx.clone(), ctx.input(|i| i.time));
    backend.query(Query::AgentHistory { domain }, ctx, move |r: Result<Vec<AgentTurn>, String>| {
        {
            let mut s = st.lock().unwrap();
            let turns = match r {
                Ok(t) => t,
                Err(e) if restarting(&e) => {
                    s.resend.push((key, q, now + 3.0));
                    return;
                }
                Err(_) => Vec::new(),
            };
            let since = s.turns.iter().find(|t| t.id == key).map_or(i64::MAX, |t| t.at);
            let known: Vec<String> = s.aliases.values().cloned().collect();
            if let Some(id) = begun(&turns, &prompt, since, &known) {
                given(&mut s, &key, id);
                return;
            }
        }
        dispatch(st, &b, &c, key, q);
    });
}

impl AgentPane {
    /// Keep the thread loaded and its runs followed without the Agents tab
    /// drawn: the Inputs page sends to the agent too (operator, 2026-10-15:
    /// "Agents comes first, then R, Py, and Shell, agents treated like the
    /// others"). Cheap when the tab is also showing - a run already being
    /// polled is not asked twice.
    pub fn tick(&mut self, backend: &Backend, ctx: &egui::Context, domain: Option<&DomainInfo>) {
        let Some(d) = domain else { return };
        // Messages sent while Cove restarted, once it may be back.
        let now = ctx.input(|i| i.time);
        let due: Vec<(String, Query)> = {
            let mut s = self.st.lock().unwrap();
            let (go, wait): (Vec<_>, Vec<_>) = std::mem::take(&mut s.resend).into_iter().partition(|(_, _, at)| *at <= now);
            s.resend = wait;
            go.into_iter().map(|(k, q, _)| (k, q)).collect()
        };
        for (key, q) in due {
            ask_again(self.st.clone(), backend, ctx, key, q);
        }
        if !self.st.lock().unwrap().resend.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        if self.st.lock().unwrap().loaded_for != d.host {
            self.load(backend, ctx, &d.host);
            load_know(&self.know, backend, ctx, d);
            self.show_know = None;
        }
        self.poll(backend, ctx);
        self.speak_done(backend, ctx);
        self.poll_queue(backend, ctx, &d.host);
    }

    /// The queue, over the message box: one line per ask, moved up or down,
    /// dropped, or run now beside the run going (operator, 2026-12-15:
    /// "messages staged can be submitted now as an option in their
    /// up/down/x/send now"). The server has them: closing Cove loses none.
    fn queue_rows(&mut self, ui: &mut egui::Ui, backend: &Backend, domain: &str) {
        let q = {
            let s = self.st.lock().unwrap();
            // Those on their way show at once.
            let sending = s.adding.iter().filter(|(a, _)| !s.queue.iter().any(|q| q.id == a.id)).map(|(a, _)| crate::api::QueuedAsk { id: a.id.clone(), text: a.text.clone(), starting: true, ..Default::default() });
            s.queue.iter().cloned().chain(sending).collect::<Vec<_>>()
        };
        if q.is_empty() {
            return;
        }
        let mut act: Option<(String, &str)> = None;
        egui::Frame::new().fill(theme::surface()).stroke(egui::Stroke::new(1.0, theme::pane_brd())).corner_radius(8).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let when = if q.len() == 1 { "it goes when the run going ends, Cove open or closed" } else { "they go when the run going ends, Cove open or closed" };
            // Queue or run at once is chosen in the bar above the box
            // (operator, 2026-12-16: "could just as well be up there with
            // opus auto 1 min").
            ui.label(RichText::new(format!("Queued · {} - {when}", q.len())).size(12.5).strong().color(theme::text_strong()));
            for (i, ask) in q.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(format!("{}.", i + 1)).size(12.5).color(theme::text_strong()));
                    let line = ask.text.lines().next().unwrap_or("");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ask.starting {
                            ui.label(RichText::new("sending…").size(12.5).color(theme::text_strong()));
                        } else {
                            if ui.small_button("✕").on_hover_text("drop it").clicked() {
                                act = Some((ask.id.clone(), "drop"));
                            }
                            if i + 1 < q.len() && ui.small_button("↓").on_hover_text("later").clicked() {
                                act = Some((ask.id.clone(), "down"));
                            }
                            if i > 0 && ui.small_button("↑").on_hover_text("sooner").clicked() {
                                act = Some((ask.id.clone(), "up"));
                            }
                            if ui.small_button("Run now").on_hover_text("send this one now, as its own run beside the one going").clicked() {
                                act = Some((ask.id.clone(), "now"));
                            }
                        }
                        ui.add(egui::Label::new(RichText::new(line).size(12.5).color(theme::text())).truncate()).on_hover_text(ask.text.as_str());
                    });
                });
                if !ask.error.is_empty() {
                    ui.add(egui::Label::new(RichText::new(format!("It has not started: {}", ask.error)).size(12.5).strong().color(theme::text_strong())).wrap());
                }
            }
        });
        if let Some((id, op)) = act {
            self.queue_op(backend, &ui.ctx().clone(), domain, op, id, None);
        }
    }

    /// Each run that finished with Speak on: its reply goes to brief.rs
    /// `spoken`, and what comes back, if anything, plays.
    fn speak_done(&mut self, backend: &Backend, ctx: &egui::Context) {
        let due: Vec<String> = std::mem::take(&mut self.st.lock().unwrap().to_speak);
        for id in due {
            let Some((asked, reply, _)) = self.turn_text(&id) else { continue };
            backend.query(Query::Spoken { asked, reply }, ctx, |r: Result<crate::api::Spoken, String>| {
                if let Some(s) = r.ok().filter(|s| !s.audio.is_empty()) {
                    crate::ui::agent::voice::play::start(&s.audio);
                }
            });
        }
    }

    /// Send `text` as the person's next turn, as the composer would (the
    /// console's tail goes with it when shared). Returns the turn's key.
    pub fn ask(&mut self, backend: &Backend, ctx: &egui::Context, domain: &str, text: &str, console_tail: &str) -> String {
        let draft = std::mem::replace(&mut self.input, text.to_owned());
        let dictated = std::mem::take(&mut self.spoken);
        self.send(backend, ctx, domain, console_tail);
        self.spoken = dictated;
        self.input = draft;
        format!("+{}", self.sent)
    }

    /// A turn by its key: what was asked, the reply so far, and whether it
    /// has finished.
    pub fn turn_text(&self, key: &str) -> Option<(String, String, bool)> {
        let s = self.st.lock().unwrap();
        let id = s.aliases.get(key).map(String::as_str).unwrap_or(key);
        let t = s.turns.iter().find(|t| t.id == id)?;
        let reply: String = t.events.iter().filter(|e| e.kind == "text" || e.kind == "error").map(|e| e.text.as_str()).collect::<Vec<_>>().join("");
        Some((t.prompt.clone(), reply, t.done))
    }

    fn stop(&self, backend: &Backend, ctx: &egui::Context, id: String) {
        backend.query(Query::AgentStop { id }, ctx, |_: Result<bool, String>| {});
    }

    /// The tab's body: the thread, live, and the prompt. Returns the code to
    /// run in a console: a ▶ clicked under a reply, or what auto-run took.
    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, domain: Option<&DomainInfo>, console_tail: &str) -> Vec<(Lang, String)> {
        refresh_local(backend, ctx);
        refresh_offered(backend, ctx);
        let Some(d) = domain else {
            theme::empty(ui, "No project open", "Open one in App and its agent works here, in that project's thread.");
            return Vec::new();
        };
        // The box as it is typed, kept (drafts.rs): a restart or reload brings
        // it back; each site has its own.
        if self.draft_for != d.host {
            let kept = crate::ui::agent::drafts::load(&d.host);
            if !self.draft_for.is_empty() || self.input.trim().is_empty() {
                self.input = kept;
            }
            self.draft_for = d.host.clone();
            self.draft_saved = self.input.clone();
        } else if self.input != self.draft_saved {
            crate::ui::agent::drafts::save(&d.host, &self.input);
            self.draft_saved = self.input.clone();
        }
        self.thread_actions(backend, ctx, &d.host);
        let mut run: Vec<(Lang, String)> = std::mem::take(&mut self.st.lock().unwrap().outbox);
        let auto_n = run.len();
        if self.st.lock().unwrap().loaded_for != d.host {
            self.load(backend, ctx, &d.host);
            load_know(&self.know, backend, ctx, d);
            self.show_know = None;
        }
        {
            // Unanswered too long: asked again, keeping what is on screen.
            let now = ctx.input(|i| i.time);
            let mut s = self.st.lock().unwrap();
            if s.loading && s.loaded_for == d.host && now - s.asked_at > LOAD_AGAIN {
                s.retry_for = d.host.clone();
                s.retry_at = now;
                s.loaded_for.clear();
                ctx.request_repaint();
            } else if s.loading {
                ctx.request_repaint_after(std::time::Duration::from_secs(1));
            }
        }
        self.poll(backend, ctx);
        let (live, starting, loading, spent) = {
            let s = self.st.lock().unwrap();
            let (mut api, mut plan) = (0.0, 0.0);
            for t in &s.turns {
                if let Some(c) = s.costs.get(&t.id) {
                    *if s.subs.contains(&t.id) { &mut plan } else { &mut api } += c;
                }
            }
            let spent = (api, plan);
            (s.live.keys().cloned().collect::<Vec<_>>(), s.starting, s.loading, spent)
        };
        let going = live.len() + starting;

        let (mut stop_all, mut reload) = (false, false);
        let mut stop: Option<String> = self.stop_turn.take();
        // New thread asked from inside a turn (the thread-too-long advice).
        let mut start_anew = false;
        // The message that never got its answer, for the new thread's box.
        let mut again: Option<String> = None;
        // A phone's width (operator, 2026-10-15: "Cove looks rough on
        // mobile"): the strip keeps the model, what is running and Stop; the
        // switches move into a ⋯ menu instead of drawing over each other.
        let narrow = ui.available_width() < 640.0;
        // One row (operator, 2026-11-17: "the this site box of two rows of
        // mainly nothing is wildly wasteful of space"), grouped so it does not
        // read as muddled (a person's request, 2026-10-18, which had split it
        // in two): whose thread and how the next message goes out on the
        // left, a divider, what is going on and the actions on the right.
        let mut auto = self.auto_run.load(Ordering::Relaxed);
        let switches = |ui: &mut egui::Ui, share: &mut bool, auto: &mut bool| {
            ui.checkbox(share, RichText::new("see console").size(11.5))
                .on_hover_text("send the end of the R console with each message, so the agent sees what you ran and what it printed");
            ui.checkbox(auto, RichText::new("auto-run").size(11.5))
                .on_hover_text("run the code the agent replies with in the console as soon as it arrives - off: a ▶ under each block runs it");
        };
        // On a phone the row is there only while something runs, to show it
        // and stop it (operator, 2026-11-13: "this site when running stop
        // refresh ... I'm not entirely sure that whole row is also necessary on
        // mobile"): idle, the thread has the room. The console's switches stay
        // at their saved values; the thread reloads by itself.
        // Folded by hand, or a pane too short to read a thread in: then only
        // the composer, its site/Exec row at the top - a short Agents window
        // had cut the composer off at its bottom (operator's screenshot,
        // 2026-11-17: "only show the cove/exec row and the text box ... we
        // want to look at the files as they move and the app").
        let short = ui.available_height() < 240.0;
        let folded = self.thread_folded || short;
        self.short_pane = short;
        if folded {
        } else if narrow {
            if !live.is_empty() || going > 0 {
                theme::strip(ui, theme::TOOL_H, theme::bg(), |ui| {
                    ui.add_space(6.0);
                    theme::state_mark(ui, theme::State::Active, "");
                    self.running_menu(ui, &format!("{going} running"));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add_space(4.0);
                        if !live.is_empty() {
                            stop_all = theme::tool(ui, "■ Stop", "stop every run going in this thread").clicked();
                        }
                    });
                });
            }
        } else {
        theme::strip(ui, theme::TOOL_H, theme::bg(), |ui| {
            ui.add_space(6.0);
            // Whose thread, not the domain again: the project switcher above
            // names it (operator, 2026-10-25: "many repetitive views of the
            // domain name"). The host stays on hover.
            let head = self.scope_label.clone().unwrap_or_else(|| "this site".to_owned());
            ui.add(egui::Label::new(RichText::new(head).monospace().size(11.5).strong().color(theme::text_strong())).truncate()).on_hover_text(format!("the agent for {}", d.host));
            if !narrow {
                theme::tool_sep(ui);
                ui.spacing_mut().item_spacing.x = 8.0;
                switches(ui, &mut self.share_console, &mut auto);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                ui.spacing_mut().item_spacing.x = 10.0;
                if !narrow && theme::tool(ui, if self.split { "Console ✓" } else { "Console" }, "the R console under the agent - watch what it runs").clicked() {
                    self.split = !self.split;
                }
                // A phone keeps one row (operator, 2026-11-07: a second row
                // held only the ⋯ menu - "poor use of white space"): the
                // switches and the console go into the ⋯ at this row's end.
                if narrow {
                    ui.menu_button(RichText::new("•••").size(17.0), |ui| {
                        switches(ui, &mut self.share_console, &mut auto);
                        ui.separator();
                        if ui.button(if self.split { "Hide the console" } else { "Console under the agent" }).clicked() {
                            self.split = !self.split;
                            ui.close();
                        }
                    });
                }
                ui.label(RichText::new("?").size(12.0).color(theme::hush())).on_hover_ui(trust_legend);
                reload = theme::tool(ui, "⟳", "load the thread again (turns from the in-app chat too)").clicked();
                if !live.is_empty() {
                    stop_all = theme::tool(ui, if narrow { "■ Stop runs" } else { "■ Stop this site's runs" }, "stops every agent run going in this site's thread - not other sites, not Exec, and not the app").clicked();
                }
                if going > 0 {
                    self.running_menu(ui, &format!("{going} running"));
                    theme::state_mark(ui, theme::State::Active, "");
                } else {
                    ui.label(RichText::new("idle").size(11.0).color(theme::hush()));
                }
                // Only into the room left of the switches: drawn regardless,
                // the cost landed on top of "auto-run" (#954). Short of room,
                // the plan's figure drops its words, then both go.
                if !narrow {
                    let (api, plan) = spent;
                    if plan > 0.0 {
                        let text = format!("≈${plan:.2}");
                        let text = if ui.available_width() > 170.0 { format!("{text} on your plan") } else { text };
                        if ui.available_width() > 70.0 {
                            ui.label(RichText::new(text).monospace().size(11.0).color(theme::hush()))
                                .on_hover_text("what the turns shown here that your plan paid for would have cost on the API - not money spent");
                        }
                    }
                    if api > 0.0 && ui.available_width() > 60.0 {
                        ui.label(RichText::new(format!("${api:.2}")).monospace().size(11.0).color(theme::hush())).on_hover_text("what the turns shown here billed to the API cost");
                    }
                }
            });
        });
        }
        self.auto_run.store(auto, Ordering::Relaxed);
        if stop_all {
            for id in &live {
                self.stop(backend, ctx, id.clone());
            }
        }
        if reload {
            self.st.lock().unwrap().loaded_for.clear();
        }

        // What it works from, above the thread: open while the thread is empty.
        // One line until opened: the thread keeps the room.
        let open = *self.show_know.get_or_insert(false);
        let (mut toggle, mut picked) = (false, None);
        let mut resend: Option<String> = None;
        // A decision's option pressed: sent as the answer.
        let mut decided: Option<String> = None;
        let (mut listen, mut listen_stop): (Option<(String, String)>, bool) = (None, false);
        {
            let k = self.know.lock().unwrap();
            if k.loaded_for == d.host && !folded {
                know_panel(ui, &k, open, &mut toggle, &mut self.open, &mut run);
            }
        }
        if toggle {
            self.show_know = Some(!open);
        }

        let input_id = egui::Id::new(("agent-input", self.ns()));
        let out_h = (ui.available_height() - self.composer_h - 12.0).max(60.0);
        if !folded {
        egui::Frame::new().fill(theme::bg()).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
            ui.set_height(out_h);
            // Selecting text past the top or bottom of the thread scrolls it,
            // faster the further out the pointer is, so one drag can take in
            // many turns (operator, 2026-10-18: "when i get to top of window
            // scroll copy stops"). Only for a drag that began in the thread.
            let r = self.thread_rect;
            let auto = ui.input(|i| {
                let (Some(p), Some(o)) = (i.pointer.interact_pos(), i.pointer.press_origin()) else { return 0.0 };
                if !i.pointer.primary_down() || !r.contains(o) || r.width() <= 0.0 {
                    return 0.0;
                }
                let edge = 14.0;
                if p.y < r.top() + edge {
                    -((r.top() + edge - p.y) * 0.6).clamp(3.0, 40.0)
                } else if p.y > r.bottom() - edge {
                    ((p.y - (r.bottom() - edge)) * 0.6).clamp(3.0, 40.0)
                } else {
                    0.0
                }
            });
            // A new project's thread (the heading and the suggestions) starts at its
            // top: stuck to the bottom, a phone showed the last suggestion and cut
            // "What should <site> be?" off above it (operator's iPhone, 2026-11-30).
            let n_turns = self.st.lock().unwrap().turns.len();
            let frame = ctx.cumulative_frame_nr();
            if frame > self.drawn_frame + 1 || (n_turns > 0 && !self.had_turns) {
                self.jump_bottom = true;
            }
            self.drawn_frame = frame;
            self.had_turns = n_turns > 0;
            // While it loads the thread has no turns yet, and is not new: it
            // stays stuck to the bottom, so what arrives lands there.
            let fresh = n_turns == 0 && !loading;
            let jump = self.jump_bottom && n_turns > 0 && !loading && auto == 0.0;
            // A run picked in the list of those running: its newest lines at the
            // bottom of the thread, once the thread is back and drawn.
            let go = if jump || loading { None } else { self.go_turn.as_ref().and_then(|id| self.turn_ends.get(id)).copied() };
            let mut area = egui::ScrollArea::vertical().id_salt(("agent-thread", self.ns())).stick_to_bottom(auto == 0.0 && !fresh && go.is_none()).auto_shrink([false, false]);
            if auto != 0.0 {
                area = area.vertical_scroll_offset((self.thread_off + auto).max(0.0));
                ctx.request_repaint();
            } else if let Some(end) = go {
                self.go_turn = None;
                area = area.vertical_scroll_offset((end + 12.0 - ui.available_height()).max(0.0));
                ctx.request_repaint();
            }
            self.turn_ends.clear();
            let out = area.show(ui, |ui| {
                // The thread's width, measured once: one wide thing (a long
                // path in a table) grows egui's layout for everything after it,
                // so every card and bubble is pinned to this instead.
                let tw = ui.available_width();
                ui.set_width(tw);
                let thread_top = ui.min_rect().top();
                let s = self.st.lock().unwrap();
                if loading {
                    ui.horizontal(|ui| {
                        ui.add(crate::ui::kit::spinner::Spinner::new());
                        ui.label(RichText::new("loading the thread…").color(theme::muted()));
                    });
                }
                if !loading && s.turns.is_empty() {
                    if self.scope_label.is_some() {
                        // One agent across all the person's sites. It named the
                        // scope's host, which on a server of its own is the
                        // platform's exec.ndexr.io, in small grey type
                        // (ndexrtesting.com, 2026-11-27).
                        ui.add(egui::Label::new(RichText::new("What should we build?").size(26.0).strong().color(theme::text_strong())).wrap());
                        ui.add_space(4.0);
                        ui.add(egui::Label::new(RichText::new("One agent across all your sites: it reads and edits their files, runs code in the consoles and shows the result in App.").size(15.0).color(theme::text())).wrap());
                    } else if d.boxed {
                        // An R box app opens on the site that holds many apps
                        // (operator, 2026-12-09), not on a single page.
                        ui.add(egui::Label::new(RichText::new(format!("What apps should {} hold?", d.host)).size(26.0).strong().color(theme::text_strong())).wrap());
                        ui.add_space(4.0);
                        ui.add(egui::Label::new(RichText::new("One site, many apps: each is a box module in src/r/apps/. Name the apps you want; the agent builds them while you watch them appear in App.").size(15.0).color(theme::text())).wrap());
                    } else {
                        ui.add(egui::Label::new(RichText::new(format!("What should {} be?", d.host)).size(26.0).strong().color(theme::text_strong())).wrap());
                        ui.add_space(4.0);
                        ui.add(egui::Label::new(RichText::new("Say it in your own words. The agent builds it while you watch it change in App.").size(15.0).color(theme::text())).wrap());
                    }
                    ui.add_space(10.0);
                    let ideas: &[(&'static str, &'static str)] = if self.scope_label.is_some() {
                        &NEW_IDEAS
                    } else if d.boxed {
                        &BOX_IDEAS
                    } else if d.title == SITE_TITLE || d.title == "Blank" {
                        &SITE_IDEAS
                    } else {
                        &SUGGESTIONS
                    };
                    picked = suggestions(ui, ideas);
                }
                let dt = ui.input(|i| i.stable_dt).min(0.1) as f64;
                for t in &s.turns {
                    let going = !t.done && (s.live.contains_key(&t.id) || t.id.starts_with('+'));
                    if !t.prompt.is_empty() {
                        ui.add_space(6.0);
                        // Someone else's turn - a site admin's Exec at work in
                        // this site - says so above it, in amber, and its
                        // bubble is amber, not yours.
                        if !t.by.is_empty() {
                            ui.allocate_ui_with_layout(egui::vec2(tw, 18.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                ui.add_space(4.0);
                                ui.label(RichText::new(format!("{} · site admin, through Exec - not you", t.by)).size(12.5).strong().color(theme::amber()))
                                    .on_hover_text(format!("{} sent this from their own Exec, and it is working in this site", t.by));
                            });
                        }
                        user_bubble_from(ui, tw, shown_prompt(&t.prompt), false, !t.by.is_empty());
                        // Copy it, or send it again as a new run (operator,
                        // 2026-10-16: "click copy it ability and resend ability").
                        ui.allocate_ui_with_layout(egui::vec2(tw, 18.0), egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            ui.add_space(4.0);
                            if theme::tool(ui, "Resend", "send this message again - it starts a new run").clicked() {
                                resend = Some(shown_prompt(&t.prompt).to_owned());
                            }
                            if theme::tool(ui, "Copy", "copy this message").clicked() {
                                ui.ctx().copy_text(crate::ui::agent::spoken::plain(shown_prompt(&t.prompt)));
                            }
                            if t.at > 0 {
                                let (short, full) = sent_at(t.at, crate::ui::software::now_secs());
                                ui.add_space(6.0);
                                ui.label(RichText::new(short).size(12.5).color(theme::text())).on_hover_text(full);
                            }
                            // Which agent answered, when it was not Claude Code:
                            // a thread can move between agents.
                            if !t.agent.is_empty() {
                                ui.label(RichText::new(format!("· {}", t.agent)).size(12.5).strong().color(theme::text())).on_hover_text("the agent that answered this turn");
                            }
                        });
                        // The pictures it was sent with, under it - a click opens one in Files.
                        if let Some(v) = s.shots.get(&t.id) {
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                let room = ui.available_width();
                                let used: f32 = v.iter().map(|(_, tex)| thumb_size(tex, 220.0, 150.0).x + 6.0).sum();
                                ui.add_space((room - used).max(0.0));
                                for (path, tex) in v {
                                    let size = thumb_size(tex, 220.0, 150.0);
                                    let r = ui.add(egui::Image::new((tex.id(), size)).corner_radius(6).sense(egui::Sense::click()));
                                    if r.on_hover_text(format!("{path}\nclick to open it in Files")).clicked() {
                                        self.open.push(path.clone());
                                    }
                                }
                            });
                        }
                    }
                    // The reply's text, revealed as it streams.
                    let total: usize = t.events.iter().filter(|e| e.kind == "text").map(|e| e.text.chars().count()).sum();
                    if going && !self.reveal.contains_key(&t.id) {
                        self.reveal.insert(t.id.clone(), 0.0);
                    }
                    let budget = match self.reveal.get_mut(&t.id) {
                        Some(r) => {
                            let left = total as f64 - *r;
                            // Fast enough that the steps after the words are never held back long.
                            *r = (*r + dt * (left * 8.0).max(600.0)).min(total as f64);
                            let b = *r as usize;
                            if b < total {
                                ctx.request_repaint();
                            } else if !going {
                                self.reveal.remove(&t.id);
                            }
                            b
                        }
                        None => usize::MAX,
                    };
                    if t.events.is_empty() && !going {
                        continue;
                    }
                    ui.add_space(3.0);
                    // A finished reply that asks for a decision: the question
                    // first, one button per option, the report folded under
                    // it (operator review, 2026-11-28: "the one real question
                    // ... is the last line"). Agents write it as a line
                    // `DECISION: <question> [option] [option]`.
                    let asked = if going { None } else { decision_in(&t.events) };
                    let folded = asked.is_some() && !self.open_reports.contains(&t.id);
                    if let Some((q, options)) = &asked {
                        egui::Frame::new().fill(theme::primary().gamma_multiply(0.14)).stroke(egui::Stroke::new(2.0, theme::primary())).corner_radius(10).inner_margin(12).show(ui, |ui| {
                            ui.set_width(tw - 26.0);
                            ui.label(RichText::new("Your decision").size(12.5).strong().color(theme::primary()));
                            ui.add(egui::Label::new(RichText::new(q).size(15.0).strong().color(theme::text_strong())).wrap());
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                for o in options {
                                    if ui.add(theme::primary_button(o)).on_hover_text("send this as your answer").clicked() {
                                        decided = Some(o.clone());
                                    }
                                }
                            });
                            // An answer the options did not offer (operator,
                            // 2026-12-15: "need to be able to add something
                            // else when asked for a decision"). Always there,
                            // so a question with no options can be answered too.
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let draft = self.own_answer.entry(t.id.clone()).or_default();
                                let go_w = 84.0;
                                let r = ui.add(egui::TextEdit::singleline(draft).hint_text("Or answer in your own words").desired_width((ui.available_width() - go_w - 8.0).max(120.0)).min_size(egui::vec2(0.0, 28.0)));
                                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                                let ready = !draft.trim().is_empty();
                                let clicked = ui.add_enabled(ready, theme::primary_button("Answer")).on_hover_text("send this as your answer").clicked();
                                if ready && (enter || clicked) {
                                    decided = Some(draft.trim().to_owned());
                                    draft.clear();
                                }
                            });
                            ui.add_space(4.0);
                            ui.horizontal_wrapped(|ui| {
                                let word = if folded { "Read the report ▸" } else { "Fold the report ▾" };
                                if ui.add(egui::Button::new(RichText::new(word).size(13.0)).min_size(egui::vec2(0.0, 28.0))).clicked() {
                                    if folded {
                                        self.open_reports.insert(t.id.clone());
                                    } else {
                                        self.open_reports.remove(&t.id);
                                    }
                                }
                            });
                        });
                        ui.add_space(3.0);
                    }
                    if folded {
                        continue;
                    }
                    agent_card(ui, tw, |ui| {
                        let mut left = budget;
                        let mut group = 0usize;
                        let mut k = 0;
                        let ev = &t.events;
                        while k < ev.len() {
                            match ev[k].kind.as_str() {
                                "tool" => {
                                    let from = k;
                                    while k < ev.len() && ev[k].kind == "tool" {
                                        k += 1;
                                    }
                                    let live_here = going && k == ev.len();
                                    let key = (t.id.clone(), group);
                                    group += 1;
                                    let mut open = self.open_tools.contains(&key);
                                    if tool_group(ui, &ev[from..k], &mut open, live_here) {
                                        if open {
                                            self.open_tools.insert(key);
                                        } else {
                                            self.open_tools.remove(&key);
                                        }
                                    }
                                    continue;
                                }
                                "thread_full" | "trying_again" => {
                                    egui::Frame::new().fill(theme::warn().gamma_multiply(0.12)).stroke(egui::Stroke::new(1.0, theme::warn().gamma_multiply(0.5))).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(RichText::new(&ev[k].text).size(12.5).color(theme::text()));
                                        if ev[k].kind == "trying_again" {
                                            return;
                                        }
                                        ui.add_space(4.0);
                                        if ui.add(theme::primary_button("New thread")).on_hover_text("put this thread away and start fresh - your files stay; this message goes back in the box to send again").clicked() {
                                            start_anew = true;
                                            again = Some(crate::ui::agent::shown_prompt(&t.prompt).to_owned());
                                        }
                                    });
                                }
                                "error" => {
                                    egui::Frame::new().fill(theme::alt().gamma_multiply(0.12)).stroke(egui::Stroke::new(1.0, theme::alt().gamma_multiply(0.5))).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.label(RichText::new(&ev[k].text).size(12.5).color(theme::alt()));
                                        crate::ui::setup::connect_button(ui, &ev[k].text, t.at == 0 && t.id.starts_with('+') || t.at >= crate::ui::setup::session_start());
                                    });
                                }
                                _ => {
                                    let n = ev[k].text.chars().count();
                                    crate::ui::kit::md::show(ui, crate::ui::kit::md::prefix(&ev[k].text, left), 13.0, &mut run);
                                    if left < n {
                                        // The rest has not typed in yet.
                                        break;
                                    }
                                    left = left.saturating_sub(n);
                                }
                            }
                            ui.add_space(3.0);
                            k += 1;
                        }
                        // A turn with nothing new for long: Claude has not answered. A
                        // thread too long for it stalls here 15 minutes, then fails
                        // (host/agent_full.rs) - say so while there is time to act.
                        let quiet = if going && !t.id.starts_with('+') {
                            let now_t = ui.input(|i| i.time);
                            let q = self.quiet.entry(t.id.clone()).or_insert((ev.len(), now_t));
                            if q.0 != ev.len() {
                                *q = (ev.len(), now_t);
                            }
                            now_t - q.1
                        } else {
                            0.0
                        };
                        if quiet > 90.0 {
                            egui::Frame::new().fill(theme::warn().gamma_multiply(0.12)).stroke(egui::Stroke::new(1.0, theme::warn().gamma_multiply(0.5))).corner_radius(6).inner_margin(egui::Margin::symmetric(10, 6)).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let mins = (quiet / 60.0).floor() as u64;
                                let waited = if mins < 2 { "over a minute".to_owned() } else { format!("{mins} minutes") };
                                let first = if ev.iter().any(|e| e.kind == "text" || e.kind == "tool") { "nothing new from Claude" } else { "no reply from Claude yet" };
                                ui.label(RichText::new(format!("{waited}, {first}. A long piece of work can be quiet this long. If Claude does not answer, Cove sends your message again by itself, so you can leave it.")).size(12.0).color(theme::text()));
                                ui.horizontal_wrapped(|ui| {
                                    if ui.add(theme::primary_button("Stop and start a new thread")).clicked() {
                                        stop = Some(t.id.clone());
                                        start_anew = true;
                                        again = Some(crate::ui::agent::shown_prompt(&t.prompt).to_owned());
                                    }
                                    if theme::tool(ui, "Keep waiting", "leave it running").clicked() {
                                        self.quiet.insert(t.id.clone(), (ev.len(), ui.input(|i| i.time)));
                                    }
                                });
                            });
                            ui.add_space(3.0);
                        }
                        ui.horizontal_wrapped(|ui| {
                            if going {
                                // Stop sits with the work it stops, not in the bubble.
                                if !t.id.starts_with('+') && crate::ui::kit::icons::button(ui, crate::ui::kit::icons::Icon::Stop, 22.0, theme::surface_hi(), theme::alt(), true).on_hover_text("stop this run").clicked() {
                                    stop = Some(t.id.clone());
                                }
                                ui.add(crate::ui::kit::spinner::Spinner::new());
                                let now = if t.id.starts_with('+') { "starting…".to_owned() } else { ev.iter().rev().find(|e| e.kind == "tool").map_or("thinking…".to_owned(), |e| match edit_target(&e.text) {
                                    // The file it is on, with its folder (request #165).
                                    Some(f) => format!("editing · {}", f.rsplitn(3, '/').take(2).collect::<Vec<_>>().into_iter().rev().collect::<Vec<_>>().join("/")),
                                    None => format!("working · {}", e.text.split(" · ").next().unwrap_or("")),
                                }) };
                                let now = if t.by.is_empty() { now } else { format!("{}'s Exec · {now}", t.by) };
                                ui.add(egui::Label::new(RichText::new(now).size(11.5).color(theme::muted())).truncate());
                            } else {
                                let p = provenance(ev);
                                if let Some(m) = p.marker {
                                    marker(ui, m);
                                }
                                for f in p.changed.iter().take(6) {
                                    let name = f.rsplit('/').next().unwrap_or(f);
                                    if ui.add(egui::Button::new(RichText::new(format!("✎ {name}")).size(11.0).color(theme::text())).fill(theme::surface_hi()).corner_radius(99)).on_hover_text(format!("open {f} in Files")).clicked() {
                                        self.open.push(f.clone());
                                    }
                                }
                                if p.changed.len() > 6 {
                                    ui.label(RichText::new(format!("+{} more", p.changed.len() - 6)).size(11.0).color(theme::hush()));
                                }
                                if theme::tool(ui, "Copy", "copy this reply").clicked() {
                                    let text: Vec<&str> = ev.iter().filter(|e| e.kind == "text").map(|e| e.text.as_str()).collect();
                                    ui.ctx().copy_text(text.join("\n\n"));
                                }
                                // Listen: the whole reply, read aloud (brief.rs
                                // read_aloud) - preparing, then Stop while it plays.
                                if crate::ui::agent::voice::speak::shown() {
                                    let mine = s.reading.as_ref().filter(|(id, _)| *id == t.id).map(|(_, st)| st.clone());
                                    match mine {
                                        Some(Ok(false)) => {
                                            ui.add(crate::ui::kit::spinner::Spinner::new());
                                            ui.label(RichText::new("preparing to read…").size(11.5).color(theme::text()));
                                        }
                                        Some(Ok(true)) if crate::ui::agent::voice::play::playing() => {
                                            ui.ctx().request_repaint_after(std::time::Duration::from_millis(300));
                                            if theme::tool(ui, "■ Stop", "stop reading this reply").clicked() {
                                                crate::ui::agent::voice::play::stop();
                                                listen_stop = true;
                                            }
                                        }
                                        other => {
                                            let (label, tip) = match &other {
                                                Some(Err(e)) => ("▶ Listen - couldn't read it".to_owned(), format!("{e}\nclick to try again")),
                                                _ => ("▶ Listen".to_owned(), "read this reply aloud".to_owned()),
                                            };
                                            if theme::tool(ui, &label, &tip).clicked() {
                                                let text: Vec<&str> = ev.iter().filter(|e| e.kind == "text").map(|e| e.text.as_str()).collect();
                                                listen = Some((t.id.clone(), text.join("\n\n")));
                                            }
                                        }
                                    }
                                }
                                // In the row's flow, after Listen: laid right to
                                // left over the rest, it was drawn on top of
                                // Copy and Listen in a narrow pane (#954).
                                if let Some(c) = s.costs.get(&t.id) {
                                    let (text, tip) = if s.subs.contains(&t.id) {
                                        (format!("≈${c:.2} on your plan"), "what this turn would have cost on the API; your plan paid for it")
                                    } else {
                                        (format!("${c:.2}"), "what this turn cost, billed to the API")
                                    };
                                    ui.add_space(6.0);
                                    ui.label(RichText::new(text).monospace().size(10.5).color(theme::hush())).on_hover_text(tip);
                                }
                            }
                        });
                    });
                    self.turn_ends.insert(t.id.clone(), ui.min_rect().bottom() - thread_top);
                }
                // On an internal model, the end of the thread says the
                // larger models do more. In the thread, not over the
                // composer: there it changed the composer's measured height,
                // which sizes the thread, and the pane flickered on a phone
                // (operator's video, 2026-12-11; the likely cause, not
                // measured). Someone with credentials
                // gets one line pointing at the model menu, not the card.
                if let Some(why) = local_paused().filter(|_| self.model.starts_with("local:")) {
                    ui.add_space(6.0);
                    ui.add(egui::Label::new(RichText::new(crate::api::models_disabled(&why)).size(12.5).color(theme::text_strong())).wrap());
                } else if self.model.starts_with("local:") {
                    let note_id = egui::Id::new("agent-internal-note-hidden");
                    let has = ui.ctx().data(|d| d.get_temp::<bool>(egui::Id::new(HAS_CREDENTIALS))).unwrap_or(false);
                    if has || !ui.ctx().data_mut(|d| d.get_persisted::<bool>(note_id)).unwrap_or(false) {
                        ui.add_space(6.0);
                        if internal_note(ui, true) {
                            ui.ctx().data_mut(|d| d.insert_persisted(note_id, true));
                        }
                    }
                }
                ui.add_space(8.0);
                if jump {
                    let (end, _) = ui.allocate_exact_size(egui::vec2(1.0, 1.0), egui::Sense::hover());
                    ui.scroll_to_rect(end, Some(egui::Align::BOTTOM));
                }
            });
            if jump {
                self.jump_bottom = false;
                ctx.request_repaint();
            }
            crate::ui::kit::theme::follow_selection(ui, &out);
            self.thread_rect = out.inner_rect;
            self.thread_off = out.state.offset.y;
        });
        }

        if let Some(id) = stop {
            self.stop(backend, ctx, id);
        }
        if start_anew {
            self.want_new_thread = true;
            if let Some(p) = again.filter(|_| self.input.trim().is_empty()) {
                self.input = p;
            }
        }
        // Never blocked: a message sent while others work starts its own run
        // beside them, as exec's composer does.
        let mut send = false;
        // Ctrl/Cmd+Enter runs it now, beside a run going; Enter queues it -
        // or the other way round with Always run at once.
        let mut run_now = false;
        // The button beside Send while a run goes: the other of the two.
        let mut queue_it = false;
        let mut recap: Option<String> = None;
        let at_once_on = at_once(ctx);
        if ui.memory(|m| m.has_focus(input_id)) {
            send = ui.input_mut(|i| {
                let mut hit = false;
                i.events.retain(|e| match e {
                    egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. } if !modifiers.shift && !hit => {
                        hit = true;
                        run_now = modifiers.command;
                        false
                    }
                    _ => true,
                });
                hit
            });
        }
        let composer_top = ui.cursor().top();
        if ui.memory(|m| m.has_focus(input_id)) {
            for t in ui.input_mut(|i| large_pastes(&mut i.events)) {
                self.attach_text(backend, ctx, &d.path, t);
            }
        }
        if self.input.len() > BOX_TEXT_LIMIT {
            let t = std::mem::take(&mut self.input);
            self.attach_text(backend, ctx, &d.path, t);
        }
        if let Some(r) = crate::ui::kit::paste::take(&format!("agent-{}", self.ns())) {
            match r {
                Ok(t) if !t.is_empty() => {
                    if t.len() > PASTE_TEXT_LIMIT {
                        self.attach_text(backend, ctx, &d.path, t);
                        self.paste_err = None;
                    } else {
                        // Small pastes go into the input as typed.
                        if !self.input.is_empty() && !self.input.ends_with(char::is_whitespace) {
                            self.input.push(' ');
                        }
                        self.input.push_str(&t);
                        self.paste_err = None;
                    }
                }
                Ok(_) => {
                    self.paste_err = Some("Paste: the clipboard has no text".into());
                    self.paste_err_at = ctx.input(|i| i.time);
                }
                Err(e) => {
                    self.paste_err = Some(paste_words(&e));
                    self.paste_err_at = ctx.input(|i| i.time);
                }
            }
        }
        // Said once, then out of the way: it went on showing over the
        // composer long after (operator's iPhone, 2026-12-02).
        if self.paste_err.is_some() && ctx.input(|i| i.time) - self.paste_err_at > 10.0 {
            self.paste_err = None;
        }
        if self.paste_err.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_secs(1));
        }
        if !self.mic.problem(ui, ctx, backend) {
            if let Some(e) = self.mic.error().or(self.paste_err.as_deref()).or(self.dup_note.as_deref()) {
                ui.label(RichText::new(e).size(11.0).color(theme::alt()));
            }
        }
        // The composer, one rounded box (operator, 2026-10-15: "could be
        // improved and cleaner"): what is attached, the words on a full-width
        // line, then + (attach), the mic and send under them - nothing beside
        // the text to push Send off a phone's edge.
        let uploading = self.attached.lock().unwrap().iter().any(Attached::uploading);
        let ready = !self.input.trim().is_empty() || self.attached.lock().unwrap().iter().any(Attached::ready);
        self.exec_bar(ui, narrow);
        egui::Frame::new()
            .fill(theme::surface())
            .stroke(egui::Stroke::new(1.0, if ui.memory(|m| m.has_focus(input_id)) { theme::primary().gamma_multiply(0.6) } else { theme::pane_brd() }))
            .corner_radius(14)
            .inner_margin(egui::Margin { left: 10, right: 8, top: 6, bottom: 6 })
            .outer_margin(egui::Margin { left: 6, right: 6, top: 4, bottom: 6 })
            .show(ui, |ui| {
                // Never wider than the pane: on a phone, four attached
                // screenshots widened this box past the screen and Send sat
                // off its right edge (operator, 2026-10-15: "can't submit on
                // mobile").
                // And never past what is on screen: a too-wide row elsewhere
                // could still have widened the layout under it.
                let w = ui.available_width().min(ui.clip_rect().right() - ui.cursor().left() - 2.0).max(120.0);
                ui.set_width(w);
                ui.set_max_width(w);
                self.queue_rows(ui, backend, &d.host);
                self.attachment_chips(ui);
                self.carry_chip(ui);
                // No key instructions in the box (operator, 2026-12-03: "we
                // dont need agent runs shift + enter new line stuff").
                let hint = match (narrow, going > 0) {
                    (false, true) if at_once_on => "Message the agent - it runs beside the run going",
                    (false, true) => "Message the agent - it goes after the run going",
                    (true, _) | (false, false) => "Message the agent…",
                };
                // Long text scrolls inside the box, which stops growing at
                // about 40% of the pane: a pasted recipe grew it past the
                // screen and Send went with it, with nothing left to scroll
                // (operator, 2026-11-18: "the submit button disappeared and I
                // couldn't scroll or do anything").
                let max_h = (ui.clip_rect().height() * 0.4).clamp(64.0, 360.0);
                let input = &mut self.input;
                // Dictated words in their own ink and italic, typed ones in
                // the strong ink (operator, 2026-11-19: "a clearer color on
                // the screen for transcribed audio or typed in").
                let spoken_now = self.spoken.clone();
                let mut layouter = |ui: &egui::Ui, text: &dyn egui::TextBuffer, wrap: f32| {
                    let job = crate::ui::agent::spoken::composer_job(text.as_str(), &spoken_now, &egui::FontId::proportional(13.5), theme::text_strong(), theme::net(), wrap);
                    crate::ui::agent::spoken::galley(ui, job)
                };
                let box_r = egui::ScrollArea::vertical()
                    .id_salt(("agent-input", input_id))
                    .max_height(max_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.add(
                            egui::TextEdit::multiline(input)
                                .id(input_id)
                                .layouter(&mut layouter)
                                .frame(egui::Frame::NONE)
                                .desired_rows(if narrow { 1 } else { 2 })
                                .desired_width(ui.available_width())
                                .font(egui::FontId::proportional(13.5))
                                .return_key(Some(egui::KeyboardShortcut::new(egui::Modifiers::SHIFT, Key::Enter)))
                                .hint_text(RichText::new(hint).color(theme::hush())),
                        )
                    })
                    .inner;
                crate::ui::tour::mark(ui, "agent.input", box_r.rect);
                // How long it is, once it is long enough to scroll.
                let lines = self.input.lines().count();
                if lines > 12 {
                    ui.label(RichText::new(format!("{lines} lines · {} characters", self.input.chars().count())).size(11.0).color(theme::hush()));
                }
                // An empty thread is a question waiting: the cursor is in the
                // answer. Not on a phone, where it would throw up the keyboard
                // over the question.
                // Nor on a headset, where a focus taken without a click
                // brings up no keyboard and the box only looks ready.
                let empty = { let s = self.st.lock().unwrap(); !s.loading && s.loaded_for == d.host && s.turns.is_empty() };
                // On a headset a real button lies over the box until it has
                // the cursor: its click is what lets the Quest's keyboard up
                // (paste.rs, web/index.html "keys:").
                if crate::ui::kit::device::headset() {
                    let keys = format!("keys:agent-{}", self.ns());
                    if crate::ui::kit::paste::take(&keys).is_some() {
                        box_r.request_focus();
                    } else {
                        // Only the part on screen, and never over a window
                        // drawn above the box: the button would take its click.
                        let r = box_r.rect.intersect(ui.clip_rect());
                        let on_top = ctx.layer_id_at(r.center()) == Some(ui.layer_id());
                        if !box_r.has_focus() && !ctx.any_popup_open() && on_top && r.is_positive() {
                            crate::ui::kit::paste::place(ctx, &keys, r);
                        }
                    }
                }
                if empty && !narrow && !crate::ui::kit::device::coarse() && self.scope_label.is_none() && self.focused_for != d.host {
                    self.focused_for = d.host.clone();
                    box_r.request_focus();
                }
                ui.horizontal(|ui| {
                    // In Go the mic and Send are the big, thumb-first pair -
                    // the one record button and the one Send on the screen
                    // (operator, 2026-10-18: "two send buttons and recording
                    // buttons ... seems like a lot"). Attach is the same size
                    // beside them (operator, 2026-10-29: "+ button on go too
                    // small").
                    // On a phone the IDE's composer is the thumb's too: 44
                    // points, a touch target, between the desk's 32 and
                    // Go's 56 (operator, 2026-11-13: "we used to have the go
                    // mode which had larger icons").
                    let size = if self.big { 56.0 } else if narrow { 44.0 } else { 32.0 };
                    if crate::ui::kit::icons::quiet(ui, crate::ui::kit::icons::Icon::Plus, size).on_hover_text("attach files or supporting docs - they go into this domain's supporting_docs/ and the agent reads them").clicked() {
                        self.attach_pick(backend, ctx, &d.path);
                    }
                    let Self { mic, input, .. } = self;
                    mic.keep = Some(d.path.clone());
                    mic.hold = mic.hold.or_else(crate::ui::space::take_talk);
                    mic.ui_sized(ui, ctx, backend, input, size);
                    if let Some(t) = mic.take_last() {
                        self.spoken.push(t);
                    }
                    // Listen / Act as I talk, the one icon right of the mic.
                    if let Some((mode, enabled, tip)) = &self.listen {
                        let r = crate::ui::agent::voice::listen_button(ui, *mode, *enabled, tip, size);
                        if r.clicked() {
                            self.listen_clicked = true;
                        }
                    }
                    crate::ui::agent::voice::speak_button(ui, size);
                    // Paste on a touch screen, where the browser's own Paste
                    // never comes up over Cove's box (paste.rs).
                    if crate::ui::kit::paste::wanted() {
                        let r = ui.add(egui::Button::new(RichText::new("Paste").size(13.0)).min_size(egui::vec2(0.0, size)));
                        if !ctx.any_popup_open() {
                            crate::ui::kit::paste::place(ctx, &format!("agent-{}", self.ns()), r.rect);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let r = crate::ui::kit::icons::button(ui, crate::ui::kit::icons::Icon::Send, size, theme::primary(), theme::bg(), ready && !uploading);
                        if r.on_hover_text(if uploading { "waiting for the files to upload" } else { "send · Enter" }).clicked() {
                            send = true;
                        }
                        if crate::ui::space::take_send() && ready {
                            send = true;
                        }
                        // A run going: the other way to send (operator,
                        // 2026-12-15: "send a thread to the agent immediately
                        // without waiting if preferred"), as an icon since
                        // 2026-12-19 ("make the push now button smaller").
                        if going > 0 && ready && !uploading {
                            let c = if at_once_on { &crate::ui::kit::icons::ctl::QUEUE } else { &crate::ui::kit::icons::ctl::RUN_NOW };
                            if crate::ui::kit::bar::button(ui, c, crate::ui::kit::bar::Weight::Icon).clicked() {
                                send = true;
                                if at_once_on {
                                    queue_it = true;
                                } else {
                                    run_now = true;
                                }
                            }
                        }
                        // Recap, for whichever agent this is: Exec recaps every
                        // domain, a site's agent its own (operator, 2026-12-19:
                        // "recap should be a button down by submit ... with any
                        // domain, whatever is selected exec or the site level").
                        let rr = crate::ui::kit::bar::button(ui, &crate::ui::kit::icons::ctl::RECAP, crate::ui::kit::bar::Weight::Icon);
                        egui::Popup::menu(&rr).show(|ui| {
                            theme::chrome_menu(ui, 200.0);
                            let whom = if self.scope_label.is_some() { "all your sites".to_owned() } else { d.host.clone() };
                            ui.label(RichText::new(format!("Recap {whom}, the last")).size(12.5).color(theme::text()));
                            for h in RECAP_HOURS {
                                let word = if h == 1 { "1 hour".to_owned() } else { format!("{h} hours") };
                                if ui.add(egui::Button::new(RichText::new(word).size(if narrow { 15.0 } else { 13.0 })).min_size(egui::vec2(0.0, if narrow { 40.0 } else { 30.0 }))).clicked() {
                                    recap = Some(recap_prompt(h, if self.scope_label.is_some() { None } else { Some(&d.host) }));
                                    ui.close();
                                }
                            }
                        });
                    });
                });
            });
        let h = ui.cursor().top() - composer_top;
        if (h - self.composer_h).abs() > 0.5 {
            self.composer_h = h;
            ctx.request_repaint();
        }
        if let Some(q) = picked {
            self.input = q.to_owned();
            send = true;
        }
        if let Some(q) = resend {
            self.input = q;
            send = true;
        }
        if let Some(q) = recap {
            self.input = q;
            send = true;
        }
        if let Some(q) = decided {
            self.input = q;
            send = true;
            run_now = true;
        }
        if listen_stop {
            self.st.lock().unwrap().reading = None;
        }
        if let Some((id, text)) = listen {
            crate::ui::agent::voice::play::stop();
            self.st.lock().unwrap().reading = Some((id.clone(), Ok(false)));
            let st = self.st.clone();
            backend.query(Query::ReadAloud { text }, ctx, move |r: Result<crate::api::Spoken, String>| {
                let mut s = st.lock().unwrap();
                // Only if it is still the reply asked for: another Listen took over.
                if s.reading.as_ref().is_some_and(|(r_id, _)| *r_id == id) {
                    match r {
                        Ok(sp) if !sp.audio.is_empty() => {
                            crate::ui::agent::voice::play::start(&sp.audio);
                            s.reading = Some((id, Ok(true)));
                        }
                        Ok(_) => s.reading = Some((id, Err("nothing came back to play".into()))),
                        Err(e) => s.reading = Some((id, Err(e))),
                    }
                }
            });
        }
        self.console_tail = console_tail.to_owned();
        if send && !uploading {
            // A run going: the ask waits its turn (enqueue), unless asked
            // to run now or it carries files or a thread brought back, which
            // belong to this moment.
            // Others waiting: it goes behind them, not past them.
            let busy = { let s = self.st.lock().unwrap(); !s.live.is_empty() || s.starting > 0 || !s.queue.is_empty() || !s.adding.is_empty() };
            // Ctrl+Enter is always the other of the two ways.
            let run_now = if at_once_on { !(run_now || queue_it) } else { run_now };
            // A large paste is words, so it waits in line as typed words do.
            let pasted: Option<Vec<String>> = self.attached.lock().unwrap().iter().map(|f| f.path.clone().filter(|_| f.text.is_some())).collect();
            let plain = pasted.is_some() && self.carry.is_none() && self.spoken.is_empty();
            let pasted = pasted.unwrap_or_default();
            let mut typed = self.input.trim().to_owned();
            if typed.is_empty() && !pasted.is_empty() {
                typed = "Here is some text I pasted.".to_owned();
            }
            if busy && !run_now && plain && !typed.is_empty() {
                let typed = with_attachments(&typed, &pasted);
                self.attached.lock().unwrap().clear();
                self.enqueue(ctx, &d.host, console_tail, typed);
                self.input.clear();
                self.draft_saved.clear();
                crate::ui::agent::drafts::save(&d.host, "");
            } else {
                self.send(backend, ctx, &d.host, console_tail);
            }
        }
        self.ran_by_hand = run.get(auto_n..).and_then(|clicked| clicked.last()).map(|(l, _)| *l);
        run
    }

    /// The execution bar, right above the message box (operator, 2026-10-28,
    /// with two screenshots: "the exec button below would be better above"):
    /// who the turn goes to (this site or Exec), the model and how it may act
    /// (Auto, Plan, Ask). These are settings of the session, not of the
    /// message, so they sit apart from what is typed, and the top strip gives
    /// their room to the thread. It folds to one line on a phone.
    fn exec_bar(&mut self, ui: &mut egui::Ui, narrow: bool) {
        // Each site keeps the model last picked on it; the default is only
        // where a site starts (operator, 2026-12-08: "site selections need to
        // remain with whatever was used last for that site").
        let site = self.st.lock().unwrap().loaded_for.clone();
        let kept_id = egui::Id::new(("agent-model-for", site));
        // Picked for it in another window, or by another client of its thread.
        let there = self.st.lock().unwrap().pick_in.take();
        if let Some(p) = there {
            if usable(&p.model, NO_LOCAL.load(Ordering::Relaxed)) {
                ui.ctx().data_mut(|d| d.insert_persisted(kept_id, p.model));
            }
            if let Some((m, _, _)) = MODES.iter().find(|(m, _, _)| *m == p.mode) {
                self.mode = *m;
            }
        }
        let kept: Option<String> = ui.ctx().data_mut(|d| d.get_persisted(kept_id));
        self.model = kept.filter(|m| usable(m, NO_LOCAL.load(Ordering::Relaxed))).unwrap_or_else(default_model);
        let named = model_name(&self.model);
        let model = named.as_str();
        let model = if narrow { model.split(" · ").next().unwrap_or(model) } else { model }.to_owned();
        let model = model.as_str();
        let (_, mode, tip) = MODES.iter().find(|(m, _, _)| *m == self.mode).copied().unwrap_or(MODES[0]);
        // Never wider than the pane: one row too wide widened the whole
        // column, and on a phone the message box and Send went off the edge
        // with it (operator, 2026-11-27, IMG_8990: "buttons in ui are going
        // off screen"). On a phone the row keeps who, model and mode; what it
        // is about, Listen's interval, fold and the thread switch go in its ⋯
        // (ui/kit/bar.rs: one row per bar, the rest in ⋯).
        // Clipped at the sides only: a touch screen's controls are taller than
        // a fixed row, and a height clip cut the bottom of the Exec | site
        // toggle off (IMG_8992, 2026-11-27).
        let w = ui.available_width();
        // Folded or not is one choice for every thread, not one per project's
        // agent: switching projects swapped the bar between "Opus 5.5 · Auto"
        // and the full row (operator's video, 2026-12-03).
        let fold_id = egui::Id::new("agent-exec-folded");
        self.exec_folded = ui.ctx().data(|d| d.get_temp(fold_id)).unwrap_or(self.exec_folded);
        ui.horizontal(|ui| {
            ui.set_max_width(w);
            let mut clip = ui.clip_rect();
            clip.max.x = clip.max.x.min(ui.max_rect().left() + w);
            ui.set_clip_rect(clip);
            ui.add_space(8.0);
            ui.spacing_mut().item_spacing.x = 6.0;
            if self.exec_folded {
                let who = match &self.scope {
                    Some(sc) if sc.exec_on => format!("Exec{}", if sc.exec_busy { " ●" } else { "" }),
                    Some(Scope { site: Some(h), .. }) => site_word(h),
                    _ => String::new(),
                };
                let line = [who.as_str(), model, mode].iter().filter(|w| !w.is_empty()).copied().collect::<Vec<_>>().join(" · ");
                if ui.add(egui::Label::new(RichText::new(format!("{line}  ▾")).size(11.5).color(theme::muted())).truncate().sense(egui::Sense::click()))
                    .on_hover_text("show who this goes to, the model and how it may act")
                    .clicked()
                {
                    self.exec_folded = false;
                }
                return;
            }
            if let Some(sc) = &self.scope {
                if let Some(all) = scope_toggle(ui, sc, false) {
                    self.scope_pick = Some(all);
                }
            }
            // What it is about: the site, the file open in Files, or the
            // folder its tree is in - Files' own composer, folded in here.
            let about = self.scope.as_ref().is_none_or(|sc| !sc.exec_on);
            let short = |p: &str| p.rsplit('/').next().unwrap_or(p).to_owned();
            if self.focus == 1 && self.focus_file.is_none() {
                self.focus = 0;
            }
            let focus_rows = |ui: &mut egui::Ui, focus: &mut u8, file: &Option<String>, folder: &str| {
                ui.selectable_value(focus, 0, "whole site").on_hover_text("the agent may work anywhere in the project");
                if let Some(f) = file.clone() {
                    ui.selectable_value(focus, 1, format!("file · {}", short(&f))).on_hover_text(format!("change only {f} - the file open in Files"));
                }
                if !folder.is_empty() {
                    let d = folder.to_owned();
                    ui.selectable_value(focus, 2, format!("folder · {}/", short(d.trim_end_matches('/')))).on_hover_text(format!("read and edit only in {d} - the folder Files shows"));
                }
            };
            if about && !narrow {
                let shown = match self.focus {
                    1 => format!("file · {}", short(self.focus_file.as_deref().unwrap_or(""))),
                    2 => format!("folder · {}/", short(self.focus_folder.trim_end_matches('/'))),
                    _ => "whole site".to_owned(),
                };
                let (file, folder) = (self.focus_file.clone(), self.focus_folder.clone());
                egui::ComboBox::from_id_salt(("agent-focus", self.ns()))
                    .width(150.0)
                    .selected_text(RichText::new(shown).size(11.5))
                    .show_ui(ui, |ui| focus_rows(ui, &mut self.focus, &file, &folder))
                    .response
                    .on_hover_text("what this message is about");
            }
            let picked = egui::ComboBox::from_id_salt(("agent-model", self.ns()))
                .width(if narrow { 76.0 } else { 200.0 })
                .height(480.0)
                .selected_text(RichText::new(model).size(11.5))
                .show_ui(ui, |ui| {
                    let was = self.model.clone();
                    model_menu(ui, &mut self.model);
                    if self.model != was {
                        let m = self.model.clone();
                        self.st.lock().unwrap().picked_here(&m, "");
                        ui.ctx().data_mut(|d| d.insert_persisted(kept_id, m));
                    }
                })
                .response;
            // Anthropic's Commercial Terms D.3 (tell people Claude's factual
            // claims are not to be relied on unchecked), in the picker's help
            // bubble and only while Claude is the agent - not a line under the
            // composer on every turn (operator, 2026-11-22: "maybe in a help
            // bubble and not when other agents are used").
            let claude = !["gpt-", "opencode", "local:", "acp:"].iter().any(|p| self.model.starts_with(p));
            picked.on_hover_text(if claude {
                "the model the agent runs on. It is Claude, an AI: check its work before you rely on it"
            } else {
                "the model the agent runs on"
            });
            // Learn points at the modes (learn.rs): the picker while it is
            // shut, each mode while it is open.
            let mut items = Vec::new();
            let was = self.mode;
            let picker = egui::ComboBox::from_id_salt(("agent-mode", self.ns()))
                .width(if narrow { 52.0 } else { 70.0 })
                .selected_text(RichText::new(mode).size(11.5))
                .show_ui(ui, |ui| {
                    for (m, l, t) in MODES {
                        let r = ui.selectable_value(&mut self.mode, m, l);
                        items.push((m, r.rect));
                        r.on_hover_text(t);
                    }
                })
                .response;
            if self.mode != was {
                self.st.lock().unwrap().picked_here("", self.mode);
            }
            for (id, m) in [("agent.mode.ask", "ask"), ("agent.mode.plan", "plan"), ("agent.mode.auto", "build")] {
                let at = items.iter().find(|(x, _)| *x == m).map_or(picker.rect, |(_, r)| *r);
                crate::ui::tour::mark(ui, id, at);
            }
            picker.on_hover_text(format!("{mode}: {tip}"));
            // What a message sent while a run goes does: waits, or runs at
            // once beside it. In the bar with the model and the mode
            // (operator, 2026-12-16), in words, not a checkbox in the queue.
            if !narrow {
                send_when_picker(ui, self.ns());
            }
            // How often Listen hands over a piece, beside the mode it works
            // with, and named: "1 min" alone said nothing (operator, 2026-12-16).
            if self.listen.is_some() && !narrow {
                ui.label(RichText::new("Listen").size(11.5).color(theme::text()));
                crate::ui::agent::voice::piece_field(ui, &mut self.listen_secs, self.listen_left);
            }
            // The thread put away or brought back; while away, a run going
            // still shows here.
            if self.thread_folded || self.short_pane {
                if let Some(w) = self.doing() {
                    theme::state_mark(ui, theme::State::Active, "");
                    let n = {
                        let s = self.st.lock().unwrap();
                        s.live.len() + s.starting
                    };
                    self.running_menu(ui, &if n > 1 { format!("{n} running") } else { w });
                    ui.ctx().request_repaint_after(std::time::Duration::from_millis(500));
                }
            }
            let thread_ctl = if self.thread_folded { crate::ui::kit::icons::ctl::SHOW_THREAD } else { crate::ui::kit::icons::ctl::HIDE_THREAD };
            if narrow {
                let (file, folder) = (self.focus_file.clone(), self.focus_folder.clone());
                let listening = self.listen.is_some();
                let busy = self.busy();
                let short_pane = self.short_pane;
                let (focus, secs) = (&mut self.focus, &mut self.listen_secs);
                let (mut fold, mut thread, mut new_t, mut all_t) = (false, false, false, false);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.add_space(4.0);
                    bar::more(ui, "more: what it is about, sending while busy, Listen, fold, the thread", |ui| {
                        send_when_rows(ui);
                        ui.separator();
                        if about {
                            ui.label(RichText::new("About").size(11.5).color(theme::text()));
                            focus_rows(ui, focus, &file, &folder);
                            ui.separator();
                        }
                        if listening {
                            ui.label(RichText::new("Listen hands over every").size(11.5).color(theme::text()));
                            for p in crate::ui::agent::voice::PIECES {
                                ui.selectable_value(secs, p, crate::ui::agent::voice::piece_words(p));
                            }
                            ui.separator();
                        }
                        fold |= bar::menu_item(ui, &crate::ui::kit::icons::ctl::FOLD_MESSAGE, true);
                        if !short_pane {
                            thread |= bar::menu_item(ui, &thread_ctl, true);
                        }
                        new_t |= bar::menu_item(ui, &crate::ui::kit::icons::ctl::NEW_THREAD, !busy);
                        all_t |= bar::menu_item(ui, &crate::ui::kit::icons::ctl::THREADS, true);
                    });
                });
                self.want_new_thread |= new_t;
                self.want_threads |= all_t;
                if fold {
                    self.exec_folded = true;
                }
                if thread {
                    self.thread_folded = !self.thread_folded;
                }
                return;
            }
            // Fold and the thread switch in the ⋯, each with its word: as two
            // bare icons (˄ and a box) nobody could tell what they did
            // (operator, 2026-12-16: "idk what that means").
            let short_pane = self.short_pane;
            let (mut fold, mut thread, mut new_t, mut all_t) = (false, false, false, false);
            let busy = self.busy();
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                bar::more(ui, "more: fold this panel, new thread, past threads, show or hide the thread", |ui| {
                    fold |= bar::menu_item(ui, &crate::ui::kit::icons::ctl::FOLD_MESSAGE, true);
                    new_t |= bar::menu_item(ui, &crate::ui::kit::icons::ctl::NEW_THREAD, !busy);
                    all_t |= bar::menu_item(ui, &crate::ui::kit::icons::ctl::THREADS, true);
                    // A short pane has no room for the thread: no switch to offer.
                    if !short_pane {
                        thread |= bar::menu_item(ui, &thread_ctl, true);
                    }
                });
            });
            self.want_new_thread |= new_t;
            self.want_threads |= all_t;
            if fold {
                self.exec_folded = true;
            }
            if thread {
                self.thread_folded = !self.thread_folded;
            }
        });
        let folded = self.exec_folded;
        ui.ctx().data_mut(|d| d.insert_temp(fold_id, folded));
    }

    /// Attach a picture (a data URL: the App panel's screenshot, a paste): a
    /// thumbnail now, uploaded into `domain_dir`/supporting_docs/ as `name`.
    pub fn attach_image(&self, backend: &Backend, ctx: &egui::Context, domain_dir: &str, name: &str, data_url: &str) -> Result<(), String> {
        let b64 = data_url.split_once(',').map(|x| x.1).ok_or("not a picture")?;
        let bytes = crate::api::b64_decode(b64).ok_or("the picture did not decode")?;
        let img = image::load_from_memory(&bytes).map_err(|e| format!("not an image: {e}"))?.thumbnail(480, 480).to_rgba8();
        let ci = egui::ColorImage::from_rgba_unmultiplied([img.width() as usize, img.height() as usize], img.as_raw());
        let thumb = ctx.load_texture(format!("shot-{name}"), ci, egui::TextureOptions::LINEAR);
        let name = name.to_owned();
        self.attached.lock().unwrap().push(Attached { name: name.clone(), thumb: Some(thumb), ..Default::default() });
        let s = self.attached.clone();
        backend.upload(&format!("{domain_dir}/supporting_docs"), &name.clone(), bytes, ctx, move |r| {
            let mut v = s.lock().unwrap();
            if let Some(a) = v.iter_mut().find(|a| a.name == name && a.path.is_none() && a.error.is_none()) {
                match r {
                    Ok(p) => a.path = Some(p),
                    Err(e) => a.error = Some(e),
                }
            }
        });
        Ok(())
    }

    /// Text too big for the box: a file in `domain_dir`/supporting_docs/ that
    /// the message names, as a picked file is.
    fn attach_text(&self, backend: &Backend, ctx: &egui::Context, domain_dir: &str, text: String) {
        let slot = self.attached.clone();
        let name = {
            let mut v = slot.lock().unwrap();
            // Two in one second keep a name each: an upload replaces its namesake.
            let base = crate::ui::kit::shots::name("pasted", "data:text/plain");
            let stem = base.trim_end_matches(".txt");
            let name = std::iter::once(base.clone()).chain((2..).map(|n| format!("{stem}-{n}.txt"))).find(|n| v.iter().all(|a| a.name != *n)).unwrap_or_default();
            v.push(Attached { name: name.clone(), text: Some(text.as_str().into()), ..Default::default() });
            name
        };
        ctx.request_repaint();
        backend.upload(&format!("{domain_dir}/supporting_docs"), &name.clone(), text.into_bytes(), ctx, move |r| {
            let mut v = slot.lock().unwrap();
            if let Some(a) = v.iter_mut().find(|a| a.name == name && a.uploading()) {
                match r {
                    Ok(p) => a.path = Some(p),
                    Err(e) => a.error = Some(e),
                }
            }
        });
    }

    /// Pick files on this device and upload each into `domain_dir`/supporting_docs/.
    fn attach_pick(&self, backend: &Backend, ctx: &egui::Context, domain_dir: &str) {
        let (backend, ctx, slot) = (backend.clone(), ctx.clone(), self.attached.clone());
        let dir = format!("{domain_dir}/supporting_docs");
        let pick = async move {
            let Some(files) = crate::ui::kit::pick::files("Attach for the agent", true).await else { return };
            for f in files {
                let name = f.file_name();
                slot.lock().unwrap().push(Attached { name: name.clone(), ..Default::default() });
                ctx.request_repaint();
                let bytes = f.read().await;
                let (s, n) = (slot.clone(), name.clone());
                backend.upload(&dir, &n, bytes, &ctx, move |r| {
                    let mut v = s.lock().unwrap();
                    if let Some(a) = v.iter_mut().find(|a| a.name == name && a.path.is_none() && a.error.is_none()) {
                        match r {
                            Ok(p) => a.path = Some(p),
                            Err(e) => a.error = Some(e),
                        }
                    }
                });
            }
        };
        #[cfg(not(target_arch = "wasm32"))]
        std::thread::spawn(move || pollster::block_on(pick));
        #[cfg(target_arch = "wasm32")]
        wasm_bindgen_futures::spawn_local(pick);
    }

    /// The files attached to the message being written: name, a spinner while
    /// it uploads, × to drop it.
    fn attachment_chips(&self, ui: &mut egui::Ui) {
        let list = self.attached.lock().unwrap().clone();
        if list.is_empty() {
            return;
        }
        let mut drop = None;
        ui.horizontal_wrapped(|ui| {
            for (i, a) in list.iter().enumerate() {
                egui::Frame::new().fill(theme::surface_hi()).corner_radius(99).inner_margin(egui::Margin { left: 10, right: 4, top: 3, bottom: 3 }).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        // Images show a thumbnail; text attachments have none.
                        if let Some(tex) = &a.thumb {
                            ui.add(egui::Image::new((tex.id(), thumb_size(tex, 72.0, 48.0))).corner_radius(4));
                        }
                        if a.path.is_none() && a.error.is_none() {
                            ui.add(crate::ui::kit::spinner::Spinner::new().size(11.0));
                        }
                        let c = if a.error.is_some() { theme::alt() } else { theme::text() };
                        // Shortened here, not by the label: a truncating label
                        // takes all the width the row offers, so the chips never
                        // wrapped and pushed the composer (and Send) wider.
                        let r = ui.add(egui::Label::new(RichText::new(chip_name(&a.name)).size(11.5).color(c)));
                        let r = match &a.text {
                            Some(t) => r.on_hover_text(format!("{} characters\n\n{}…", t.chars().count(), head_of(t, 400).trim_end())),
                            None => r,
                        };
                        if let Some(e) = &a.error {
                            r.on_hover_text(match a.text {
                                Some(_) => format!("not uploaded, so it goes in the message itself: {e}"),
                                None => format!("not uploaded: {e}"),
                            });
                        } else if let Some(p) = &a.path {
                            r.on_hover_text(p);
                        }
                        if ui.add(egui::Button::new(RichText::new("×").size(12.0).color(theme::muted())).frame(false)).on_hover_text("take it off this message (the uploaded copy stays in supporting_docs/)").clicked() {
                            drop = Some(i);
                        }
                    });
                });
            }
        });
        if let Some(i) = drop {
            let mut v = self.attached.lock().unwrap();
            if i < v.len() {
                v.remove(i);
            }
        }
        ui.add_space(2.0);
    }
}

// ── what the agent works from, and how far to trust an answer ───────────────
//
// commons.ndexr.io runs posit-dev/commons, whose agents answer from three
// layers - trusted calculations, a context layer of documents, the raw data -
// and mark every answer by how it was produced: Trusted, Cited or Untrusted,
// derived from what the agent actually did, never from what it says
// (operator, 2026-10-15: "the agents in cove.ndexr.io should be inspired by
// commons.ndexr.io's posit commons app ... take the best ideas and themes").
// In Cove the domain's own docs are the context layer, the commands those docs
// give are the trusted recipes, and each finished turn gets a marker from its
// tool steps.

/// A command a domain's docs give, under the heading it sits beneath.
#[derive(Clone, Debug, PartialEq)]
pub struct Recipe {
    pub label: String,
    pub lang: Lang,
    pub code: String,
    /// The doc it came from (a file name).
    pub from: String,
}

#[derive(Default)]
struct Know {
    loaded_for: String,
    loading: bool,
    /// The domain's docs: CLAUDE.md, CONTEXT.md, README, AGENTS*.md, docs/*.md.
    docs: Vec<String>,
    recipes: Vec<Recipe>,
}

/// Docs the agent reads as context, by name at a domain's root.
fn is_doc(name: &str) -> bool {
    let n = name.to_ascii_lowercase();
    matches!(n.as_str(), "claude.md" | "context.md" | "readme.md" | "agents.md") || (n.starts_with("agents") && n.ends_with(".md"))
}

fn load_know(know: &Arc<Mutex<Know>>, backend: &Backend, ctx: &egui::Context, d: &DomainInfo) {
    // A project not on this machine yet has no folder: listing "" read the
    // server's own working folder and asked for /CLAUDE.md, /README.md …
    if d.path.is_empty() {
        *know.lock().unwrap() = Know { loaded_for: d.host.clone(), ..Default::default() };
        return;
    }
    *know.lock().unwrap() = Know { loaded_for: d.host.clone(), loading: true, ..Default::default() };
    let (k, host, root, b, c) = (know.clone(), d.host.clone(), d.path.clone(), backend.clone(), ctx.clone());
    backend.query(Query::ListDir { path: root.clone(), all: false }, ctx, move |r: Result<Listing, String>| {
        let Ok(l) = r else {
            k.lock().unwrap().loading = false;
            return;
        };
        let mut docs: Vec<String> = l.entries.iter().filter(|e| !e.dir && is_doc(&e.name)).map(|e| format!("{root}/{}", e.name)).collect();
        // CLAUDE.md, then CONTEXT.md, then the rest.
        docs.sort_by_key(|p| match p.rsplit('/').next().unwrap_or("").to_ascii_lowercase().as_str() {
            "claude.md" => 0,
            "context.md" => 1,
            _ => 2,
        });
        {
            let mut g = k.lock().unwrap();
            if g.loaded_for != host {
                return;
            }
            g.docs = docs.clone();
            g.loading = false;
        }
        let has_docs = l.entries.iter().any(|e| e.dir && e.name == "docs");
        for p in docs.iter().take(4) {
            let (k, host) = (k.clone(), host.clone());
            b.query(Query::ReadFile { path: p.clone() }, &c, move |r: Result<FileText, String>| {
                let Ok(f) = r else { return };
                let mut g = k.lock().unwrap();
                if g.loaded_for != host {
                    return;
                }
                let from = f.path.rsplit('/').next().unwrap_or("").to_owned();
                for r in recipes(&f.text, &from) {
                    if g.recipes.len() < 12 && !g.recipes.iter().any(|x| x.code == r.code) {
                        g.recipes.push(r);
                    }
                }
            });
        }
        if has_docs {
            let (k, host, root) = (k.clone(), host.clone(), root.clone());
            b.query(Query::ListDir { path: format!("{root}/docs"), all: false }, &c, move |r: Result<Listing, String>| {
                let Ok(l) = r else { return };
                let mut g = k.lock().unwrap();
                if g.loaded_for == host {
                    g.docs.extend(l.entries.iter().filter(|e| !e.dir && e.name.ends_with(".md")).take(12).map(|e| format!("{root}/docs/{}", e.name)));
                }
            });
        }
    });
}

/// The short fenced blocks of a doc a console can run, each under the heading
/// above it: the commands the domain itself documents.
pub fn recipes(text: &str, from: &str) -> Vec<Recipe> {
    let mut out = Vec::new();
    let mut heading = String::new();
    let mut open: Option<(Lang, String)> = None;
    let mut skip = false;
    for line in text.lines() {
        let t = line.trim_start();
        if t.starts_with("```") {
            match open.take() {
                Some((lang, code)) => {
                    let code = code.trim_end().to_owned();
                    let n = code.lines().count();
                    if (1..=8).contains(&n) && !code.contains('<') {
                        let label = if heading.is_empty() { from.to_owned() } else { heading.clone() };
                        out.push(Recipe { label, lang, code, from: from.to_owned() });
                    }
                }
                None if skip => skip = false,
                None => {
                    // An untagged fence under a "Check it" / "Run" / "Build"
                    // heading is a shell recipe too (commons.ndexr.io's are).
                    let tag = t.trim_start_matches('`').trim();
                    let h = heading.to_ascii_lowercase();
                    let shellish = tag.is_empty() && ["check", "run", "build", "test", "start", "install", "deploy", "verify", "usage"].iter().any(|w| h.contains(w));
                    match crate::ui::kit::md::fence_lang(tag).or(if shellish { Some(Lang::Shell) } else { None }) {
                        Some(l) => open = Some((l, String::new())),
                        None => skip = true,
                    }
                }
            }
            continue;
        }
        if let Some((_, code)) = &mut open {
            code.push_str(line);
            code.push('\n');
        } else if !skip && t.starts_with('#') {
            heading = t.trim_start_matches('#').trim().to_owned();
        }
    }
    out
}

/// How an answer was produced, read off its tool steps the way commons
/// derives its provenance outcome: deterministically, never from the model.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Marker {
    /// It only read and searched the domain: nothing changed, nothing ran.
    Looked,
    /// It changed files or ran commands, after reading the domain's docs.
    Grounded,
    /// It changed files or ran commands without reading the docs: check it.
    Unchecked,
}

#[derive(Default)]
pub struct Provenance {
    pub marker: Option<Marker>,
    /// The files it wrote or edited, in order, once each.
    pub changed: Vec<String>,
}

/// The file a tool step writes or edits ("Edit · /d/x/module.r"), if it is
/// one of those steps.
pub fn edit_target(step: &str) -> Option<&str> {
    let (name, what) = step.split_once(" · ")?;
    (matches!(name, "Edit" | "Write" | "MultiEdit" | "NotebookEdit") && !what.is_empty() && !plan_file(what)).then_some(what)
}

/// The agent's own plan (~/.claude/plans/<three-words>-<hash>.md): its working
/// notes, not a file of the site, so a turn never names it (#954: the id
/// "deep-drifting-flurry-of-e985d189-….md" sat in the turn's header).
fn plan_file(path: &str) -> bool {
    path.contains("/.claude/plans/")
}

pub fn provenance(events: &[AgentEvent]) -> Provenance {
    let mut p = Provenance::default();
    let (mut tools, mut acted, mut grounded) = (0, false, false);
    for e in events.iter().filter(|e| e.kind == "tool") {
        tools += 1;
        let (name, what) = e.text.split_once(" · ").unwrap_or((e.text.as_str(), ""));
        match name {
            "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => {
                acted = true;
                if !what.is_empty() && !plan_file(what) && !p.changed.iter().any(|c| c == what) {
                    p.changed.push(what.to_owned());
                }
            }
            // A command that says it only looks ("Read every guide doc",
            // "Count the rows") is looking; any other command is acting.
            "Bash" if looks_only(what) => {}
            "Bash" | "Task" | "Agent" => acted = true,
            _ => {
                let w = what.to_ascii_lowercase();
                if ["claude.md", "context.md", "readme", "agents", "/docs/"].iter().any(|d| w.contains(d)) {
                    grounded = true;
                }
            }
        }
    }
    p.marker = match (tools, acted, grounded) {
        (0, _, _) => None,
        (_, false, _) => Some(Marker::Looked),
        (_, true, true) => Some(Marker::Grounded),
        (_, true, false) => Some(Marker::Unchecked),
    };
    p
}

/// A step summary that starts with a verb that only reads.
fn looks_only(what: &str) -> bool {
    const READ: [&str; 18] = ["read", "list", "count", "show", "check", "find", "print", "look", "inspect", "get", "search", "grep", "cat", "view", "verify", "see", "compare", "measure"];
    let first = what.split_whitespace().next().unwrap_or("").to_ascii_lowercase();
    READ.contains(&first.as_str())
}

impl Marker {
    fn look(self) -> (&'static str, &'static str, egui::Color32, &'static str) {
        match self {
            Marker::Looked => ("✓", "Looked only", theme::ok(), "It read and searched this domain (and ran only commands that look) and changed nothing - the answer comes from the domain's own files."),
            Marker::Grounded => ("“", "Grounded", theme::primary(), "It changed files or ran commands, after reading this domain's docs (CLAUDE.md, CONTEXT.md, docs/)."),
            Marker::Unchecked => ("!", "Check it", theme::warn(), "It changed files or ran commands without reading this domain's docs first - look over what it did."),
        }
    }
}

fn marker(ui: &mut egui::Ui, m: Marker) {
    let (icon, word, color, tip) = m.look();
    egui::Frame::new().fill(color.gamma_multiply(0.14)).stroke(egui::Stroke::new(1.0, color.gamma_multiply(0.6))).corner_radius(99).inner_margin(egui::Margin::symmetric(8, 2)).show(ui, |ui| {
        ui.label(RichText::new(format!("{icon} {word}")).size(11.0).color(color));
    })
    .response
    .on_hover_text(tip);
}

fn trust_legend(ui: &mut egui::Ui) {
    ui.set_max_width(320.0);
    ui.label(RichText::new("Each finished answer is marked by what the agent did - read off its steps, not its words:").size(12.0));
    for m in [Marker::Looked, Marker::Grounded, Marker::Unchecked] {
        let (icon, word, color, tip) = m.look();
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(format!("{icon} {word}")).size(12.0).color(color));
            ui.label(RichText::new(tip).size(11.5).color(theme::muted()));
        });
    }
    ui.label(RichText::new("No marker: it answered without using a tool.").size(11.5).color(theme::text()));
}

/// The agent across every site, before any is open: things to make, where the
/// list below asks about a site that may not exist yet (2026-12-28, a first
/// start on a Mac and a Windows laptop).
const NEW_IDEAS: [(&str, &str); 4] = [
    ("Make a website about something I love", "Make a new project: a website about something I love. Ask me what it is, in one question, then build it and show it in App."),
    ("Turn a spreadsheet into charts", "Make a new project that turns a spreadsheet into charts. Start with example data so I can see it working in App, then tell me how to put my own file in."),
    ("Make a small game", "Make a new project: a small game I can play in the browser. Pick a simple idea, build it and show it in App."),
    ("Show me what software is here", "Look at the software stack on this computer and tell me, in a few plain lines, what I could make with it. Suggest three projects."),
];

/// Where to start, on an empty thread: a click sends it.
const SUGGESTIONS: [(&str, &str); 5] = [
    ("What is this domain, and how is it wired together?", "What is this domain, and how is it wired together?"),
    ("Check this site's identity in .cove/site/ - its name, line, colour and icon - and make it say what the site is for.", "Check this site's identity in .cove/site/ - its name, line, colour and icon - and make it say what the site is for."),
    ("Run this domain's checks from its docs and tell me what fails.", "Run this domain's checks from its docs and tell me what fails."),
    ("Which stack software does this app use, and what could it use?", "Which stack software does this app use, and what could it use?"),
    ("Add one small, useful feature to the app and show it in App.", "Add one small, useful feature to the app and show it in App."),
];

/// Where an R box app starts (operator, 2026-12-09): one site that holds many
/// apps. The first lays an older box project out the way the starter
/// (r-blank-shiny-box) is, so every one of them grows the same way.
const BOX_IDEAS: [(&str, &str); 6] = [
    ("Set it up to hold many apps", "This R Shiny site is built from box modules and should hold many apps. Lay it out this way, keeping everything that works: app.R at the root is the entry (options(box.path = getwd()), box::purge_cache() so a save reaches the page, box::use(src/r/main, r/log)); src/css/ and src/js/ hold the look and the browser code, served with shiny::addResourcePath as app-css and app-js (nginx owns /css/ and /js/); src/r/main.R is the site - a bar of apps, a home page with a card per app and a page per app, in a bootstrapPage with a hidden tabsetPanel; src/r/apps/ holds the apps, one box module per file, each exporting title, about, ui(id) and server(id); src/r/packages/ holds code the apps share, and registry.R there finds the apps in src/r/apps/ so main.R never names one. Turn what is here now into the first app. Mark each page with data-cove-source=\"<its file>\" and data-cove-page=\"\" and load src/js/cove-source.js (it tells Cove, with window.parent.postMessage({ cove: \"source\", path }), which file draws the page on screen, so Cove's Files and Editor follow the App). Keep r/log.r where it is. Make .cove/r/build.sh parse app.R and everything under src/r, update CONTEXT.md, show it in App, then ask me which apps I want next."),
    // Cove's Files and Editor follow the App (ui/ide/follow.rs, 2026-12-09):
    // the site names the file behind what is on screen.
    ("Make Cove follow the app", "Make Cove's Files and Editor follow this app as I click around it. Cove listens for one message from the page it frames: window.parent.postMessage({ cove: \"source\", path: \"<file, relative to the project root>\", line: <optional line> }, \"*\"), and opens that file at that line with Files at its folder. Mark each page of the site with data-cove-source=\"<its file>\" and data-cove-page=\"\" (the home page with the file that draws it, each app's page with its module under src/r/), and anything inside a page drawn by another file with that file's data-cove-source. Add src/js/cove-source.js, loaded on every page, that does nothing outside a frame (window.parent === window); on a click it sends the closest [data-cove-source] of what was clicked, and a MutationObserver on the document (class, style and hidden attributes, and children) sends the visible [data-cove-page]'s file when the page on screen changes; never the same file twice in a row. Then open App, click into an app and check Files and Editor move to its file."),
    ("Add an app", "Add an app to this site: ask me what it should do, then write it as src/r/apps/<name>.R exporting title, about, ui(id) and server(id), the same shape as the apps already there, and show it in App."),
    ("Share code between the apps", "Find code that two or more apps in src/r/apps/ repeat, move it into a box module in src/r/packages/, import it from each app with box::use, and check every app still works in App."),
    ("Give the site its own look", "Ask me for a colour or a feel, then give this site its own look in src/css/style.css: the bar of apps, the home page's cards and each app's page."),
    SITE_IDEAS[3],
];

/// The title in the node-site starter's CONTEXT.md: a person's own site, not
/// yet told what it is.
pub const SITE_TITLE: &str = "Your site";

/// Where to start on that site. What the button says, and what it sends: enough
/// for the agent to build something real at once, for a person to correct.
const SITE_IDEAS: [(&str, &str); 5] = [
    ("A portfolio of my work", "Make this a portfolio of my work: a strong headline, three project cards and a contact link. Write believable placeholder text I can replace."),
    ("A landing page for my idea", "Make this a landing page for an idea of mine: a headline, three reasons it matters and a sign-up box. Invent a plausible idea, then ask me for the real one."),
    ("A small game", "Make this a small game I can play with a mouse or a finger, with a score and a restart button. Keep it simple and make it feel good."),
    // The identity from the first minute (2026-11-30): what the site is called,
    // its line and its icon, as phones, WhatsApp and Cove's own tabs show them.
    ("Name it and give it an icon", "Ask me what this site is for, then write its identity in .cove/site/site.json - a name, a short name, one line saying what a visitor gets, a colour - and give it an icon that shows its subject (ndexr-media --dir .cove/site icon \"<subject>\"). It is what Cove's tabs, a browser tab, a phone's home screen and a WhatsApp link preview show."),
    ("A live chart of something interesting", "Make this a page with a large animated chart of something interesting, with a control I can drag to change what it shows. Generate the data in the page."),
];

fn suggestions(ui: &mut egui::Ui, ideas: &[(&'static str, &'static str)]) -> Option<&'static str> {
    let mut picked = None;
    for (says, sends) in ideas {
        let b = egui::Button::new(RichText::new(*says).size(13.5).color(theme::text())).fill(theme::surface().gamma_multiply(0.85)).stroke(egui::Stroke::new(1.0, theme::pane_brd())).corner_radius(10).min_size(egui::vec2(ui.available_width().min(460.0), 32.0));
        if ui.add(b).on_hover_text("send this to the agent").clicked() {
            picked = Some(*sends);
        }
        ui.add_space(4.0);
    }
    picked
}

/// The panel above the thread: the docs the agent reads (a click opens one in
/// Files) and the recipes they give (▶ runs one in its console - trusted
/// code, nothing the model wrote).
fn know_panel(ui: &mut egui::Ui, k: &Know, open: bool, toggle: &mut bool, opens: &mut Vec<String>, run: &mut Vec<(Lang, String)>) {
    egui::Frame::new().fill(theme::surface().gamma_multiply(0.7)).inner_margin(egui::Margin::symmetric(10, 5)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        let head = if k.loading {
            "Works from … reading the domain".to_owned()
        } else {
            format!("{} Works from · {} doc{} · {} recipe{}", if open { "⌄" } else { "›" }, k.docs.len(), if k.docs.len() == 1 { "" } else { "s" }, k.recipes.len(), if k.recipes.len() == 1 { "" } else { "s" })
        };
        if ui.add(egui::Label::new(RichText::new(head).size(11.5).color(theme::muted())).sense(egui::Sense::click())).on_hover_text("the domain's docs the agent reads, and the commands they give").clicked() {
            *toggle = true;
        }
        if !open || k.loading {
            return;
        }
        ui.add_space(2.0);
        if k.docs.is_empty() {
            ui.label(RichText::new("No CLAUDE.md, CONTEXT.md or docs/ here yet - the agent works from the code alone. Ask it to write a CONTEXT.md.").size(11.5).color(theme::text()));
        }
        ui.horizontal_wrapped(|ui| {
            for p in &k.docs {
                let name = p.rsplit('/').next().unwrap_or(p);
                let name = if p.contains("/docs/") { format!("docs/{name}") } else { name.to_owned() };
                if ui.add(egui::Button::new(RichText::new(format!("“ {name}")).size(11.0).color(theme::primary())).fill(theme::primary().gamma_multiply(0.08)).corner_radius(99)).on_hover_text(format!("context the agent reads - open {p} in Files")).clicked() {
                    opens.push(p.clone());
                }
            }
        });
        if k.recipes.is_empty() {
            return;
        }
        ui.add_space(4.0);
        egui::ScrollArea::vertical().id_salt(("agent-recipes", k.loaded_for.as_str())).max_height(120.0).auto_shrink([false, true]).show(ui, |ui| {
            for r in &k.recipes {
                ui.horizontal(|ui| {
                    let to = match r.lang {
                        Lang::Shell => "Terminal",
                        _ => "Console",
                    };
                    if theme::tool(ui, "▶", &format!("run it in the {to} - from {}, not written by the model", r.from)).clicked() {
                        run.push((r.lang, r.code.clone()));
                    }
                    ui.label(RichText::new(&r.label).size(11.5).color(theme::text()));
                    let first = r.code.lines().next().unwrap_or("");
                    let more = if r.code.lines().count() > 1 { " …" } else { "" };
                    ui.add(egui::Label::new(RichText::new(format!("{first}{more}")).monospace().size(10.5).color(theme::hush())).truncate()).on_hover_text(&r.code);
                });
            }
        });
    });
}

/// A thumbnail's size within `w` × `h`, its shape kept.
fn thumb_size(tex: &egui::TextureHandle, w: f32, h: f32) -> egui::Vec2 {
    let [tw, th] = tex.size();
    let k = (w / tw.max(1) as f32).min(h / th.max(1) as f32).min(1.0);
    egui::vec2(tw as f32 * k, th as f32 * k)
}

/// What the person asked: a teal bubble on the right, as on the Cove
/// landing page's cards. True when its ■ (stop this run) was clicked.
/// The prompt as the person typed it: a turn sent with the console's tail
/// carries that after a rule (with_console) - it is for the agent, not the bubble.
pub(crate) fn shown_prompt(p: &str) -> &str {
    // The project's brief Cove puts in front of a turn (host.rs, "[This
    // project - from Cove, not typed by the person]" ... "\n---\n") is the
    // agent's, not the bubble's: the Sites wall showed it as every prompt.
    let mut p = p;
    // A handoff from other agents in the thread (host/localagent.rs) first.
    if let Some(rest) = p.strip_prefix(crate::project::agents::HANDOFF_HEAD) {
        p = rest.split_once(crate::project::agents::HANDOFF_END).map_or(p, |(_, typed)| typed);
    }
    for head in [crate::project::modes::NOTE_HEAD, "[This project - from Cove, not typed by the person]"] {
        if let Some(rest) = p.strip_prefix(head) {
            p = rest.split_once("\n---\n").map_or(p, |(_, typed)| typed);
        }
    }
    let p = p.split("\n\n---\nI am working in ").next().unwrap_or(p);
    let p = p.split("\n\nAttached to this message (uploaded into").next().unwrap_or(p).trim();
    // The notes that tell the agent where words came from are for it, not the
    // bubble: the spoken pieces' ink says it there. Listen's own note opens a
    // piece it tagged whole.
    let p = p.strip_prefix(crate::ui::agent::spoken::NOTE).map(str::trim_start).unwrap_or(p);
    if p.starts_with('(') && p.contains(crate::ui::agent::spoken::OPEN) && (p.starts_with("(Said aloud in Cove") || p.starts_with("(Presenting: said aloud")) {
        if let Some((_, rest)) = p.split_once("\n\n") {
            return rest.trim_start();
        }
    }
    p
}

/// `other`: sent by someone else (a site admin's Exec), in amber so it never
/// reads as the viewer's own.
fn user_bubble_from(ui: &mut egui::Ui, w: f32, text: &str, stoppable: bool, other: bool) -> bool {
    let tint = if other { theme::amber() } else { theme::primary() };
    let mut stop = false;
    // A very long message shows its start; all of it is one click away.
    let whole_id = egui::Id::new(("bubble-whole", text.len(), head_of(text, 200)));
    let long = text.len() > BUBBLE_TEXT_LIMIT;
    let whole = long && ui.data(|d| d.get_temp(whole_id).unwrap_or(false));
    let all = text;
    let text = if long && !whole { head_of(all, BUBBLE_TEXT_LIMIT) } else { all };
    let max = (w * if w < 520.0 { 0.9 } else { 0.78 }).max(120.0);
    // Sized to its words: a nested right-to-left layout inside the bubble
    // stretched it to the whole height left, a tall empty box on a phone.
    let font = egui::FontId::proportional(13.0);
    let text_w = ui.fonts_mut(|f| f.layout(crate::ui::agent::spoken::plain(text), font.clone(), theme::text_strong(), max - 24.0)).size().x;
    let inner = text_w.max(if stoppable { 64.0 } else { 0.0 });
    ui.horizontal_top(|ui| {
        ui.add_space((w - inner - 22.0).max(0.0));
        egui::Frame::new()
            .fill(tint.gamma_multiply(0.13))
            .stroke(egui::Stroke::new(1.0, tint.gamma_multiply(0.35)))
            .corner_radius(egui::CornerRadius { nw: 12, ne: 12, sw: 12, se: 3 })
            .inner_margin(egui::Margin::symmetric(10, 5))
            .show(ui, |ui| {
                ui.set_width(inner);
                ui.vertical(|ui| {
                    // The person's domains in what they typed are links into
                    // Cove, as in a reply (md.rs typed).
                    // Dictated pieces in the cool ink, typed ones in the strong
                    // one, links live in both (spoken.rs).
                    let segs = crate::ui::agent::spoken::segments(text);
                    let parts: Vec<(&str, egui::Color32)> = segs.iter().map(|(said, t)| (*t, if *said { theme::net() } else { theme::text_strong() })).collect();
                    crate::ui::kit::md::typed_parts(ui, &parts, font.size, max - 24.0);
                    if long {
                        let word = if whole { "Show less".to_owned() } else { format!("Show all {} KB", all.len().div_ceil(1024)) };
                        if theme::tool(ui, &word, "a long message shows its start; Copy takes all of it").clicked() {
                            ui.data_mut(|d| d.insert_temp(whole_id, !whole));
                        }
                    }
                    if stoppable {
                        stop = theme::tool(ui, "■ stop", "stop this run").clicked();
                    }
                });
            });
    });
    stop
}

/// The agent's side: a card holding the reply, full width, its contents top
/// to bottom. A Frame takes its parent's layout, so inside the old
/// `horizontal_top` every line of a reply sat side by side off the right
/// edge - a tall, empty-looking card (operator, 2026-10-15: "nothing fits in
/// the box, lots and lots of white space").
fn agent_card(ui: &mut egui::Ui, w: f32, body: impl FnOnce(&mut egui::Ui)) {
    egui::Frame::new()
        .fill(theme::surface().gamma_multiply(0.85))
        .stroke(egui::Stroke::new(1.0, theme::pane_brd()))
        .corner_radius(egui::CornerRadius { nw: 3, ne: 10, sw: 10, se: 10 })
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            let inner = (w - 22.0).max(80.0);
            ui.set_width(inner);
            ui.set_max_width(inner);
            ui.vertical(|ui| {
                ui.set_max_width(inner);
                ui.spacing_mut().item_spacing.y = 3.0;
                body(ui);
            });
        });
}

/// A run of tool steps, folded to one quiet line ("4 steps · Read, Edit,
/// Bash"); a click opens the list. The group still working shows its steps
/// as they come, the last 12 (operator, 2026-10-15: "i did like the live
/// output"). True when it was toggled.
fn tool_group(ui: &mut egui::Ui, tools: &[AgentEvent], open: &mut bool, live: bool) -> bool {
    let mut names: Vec<&str> = Vec::new();
    for t in tools {
        let n = t.text.split(" · ").next().unwrap_or("");
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let head = format!(
        "{} {} {} · {}",
        if *open { "⌄" } else { "›" },
        tools.len(),
        if tools.len() == 1 { "step" } else { "steps" },
        names.iter().take(5).copied().collect::<Vec<_>>().join(", ")
    );
    // Truncated, not as wide as it likes: a long head pushed the card past
    // the right edge of a phone (2026-10-15).
    let r = ui.add(egui::Label::new(RichText::new(head).size(11.5).color(theme::hush())).truncate().sense(egui::Sense::click()));
    let clicked = r.on_hover_text(if *open { "fold the steps" } else { "see each step" }).clicked();
    if clicked {
        *open = !*open;
    }
    if *open || live {
        let from = if *open { 0 } else { tools.len().saturating_sub(12) };
        egui::Frame::new().inner_margin(egui::Margin { left: 10, right: 0, top: 1, bottom: 1 }).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 1.0;
            let last = tools.len() - 1;
            for (i, t) in tools.iter().enumerate().skip(from) {
                let color = if live && i == last { theme::text() } else { theme::muted() };
                ui.add(egui::Label::new(RichText::new(format!("▸ {}", t.text.trim_end().trim_end_matches('·').trim_end())).monospace().size(11.0).color(color)).truncate());
            }
        });
    }
    clicked
}

// ── a message about one file or folder (the Agents Focus menu) ─────────────


/// The folder a path is in.
pub fn folder_of(path: &str) -> &str {
    match path.rsplit_once('/') {
        Some(("", _)) => "/",
        Some((d, _)) => d,
        None => ".",
    }
}

/// `file` is the open file, if any; `folder` the folder the Files tree is in.
/// Reach 0 is the file alone; 1.. the tree's folder and its levels below.
fn ask_prompt(domain: &str, file: Option<&str>, folder: &str, reach: u8, what: &str) -> String {
    let (reach, dir) = match file {
        Some(f) if reach == 0 => (0, folder_of(f).to_owned()),
        _ => (reach.max(1), folder.to_owned()),
    };
    let scope = match reach {
        0 => format!("Change only this file, {}. Read other files if you need to, but edit nothing else.", file.unwrap_or_default()),
        1 => format!("You may read and edit the files in {dir} (this folder only, not its subfolders); nothing outside it."),
        n => format!("You may read and edit files in {dir} and up to {} level{} of subfolders below it; nothing outside {dir}.", n - 1, if n == 2 { "" } else { "s" }),
    };
    let open = file.map(|f| format!("Open file: {f}\n")).unwrap_or_default();
    format!(
        "A request from Cove's Files, in {domain}.\n\n{open}Working folder: {dir}\nReach: {scope}\n\nRequest: {what}\n\nMake the change in the file(s) directly - the person is watching them update. Then say what you changed in one or two sentences."
    )
}


/// Where the messages on their way into `domain`'s queue are kept until the
/// server has them.
fn adding_key(domain: &str) -> String {
    format!("{domain}-waiting")
}

fn keep_adding(domain: &str, adding: &[(crate::api::QueueAsk, f64)]) {
    // Times are this window's own: a new one sends them at once.
    let asks: Vec<(&crate::api::QueueAsk, f64)> = adding.iter().map(|(a, _)| (a, 0.0)).collect();
    let text = if asks.is_empty() { String::new() } else { serde_json::to_string(&asks).unwrap_or_default() };
    crate::ui::agent::drafts::save(&adding_key(domain), &text);
}

/// Always run at once: a message sent while a run goes starts its own run
/// beside it instead of queueing. Kept per browser, off by default.
fn at_once(ctx: &egui::Context) -> bool {
    ctx.data_mut(|d| d.get_persisted::<bool>(egui::Id::new("agent-send-at-once"))).unwrap_or(false)
}

fn set_at_once(ctx: &egui::Context, on: bool) {
    ctx.data_mut(|d| d.insert_persisted(egui::Id::new("agent-send-at-once"), on));
}

/// The two ways a message sent during a run can go: (at once, word, tip).
const SEND_WHEN: [(bool, &str, &str); 2] = [
    (false, "Queue while busy", "a message sent while a run is going waits, and goes when it ends · Ctrl+Enter runs one at once"),
    (true, "Run at once", "a message sent while a run is going starts its own run beside it · Ctrl+Enter queues one"),
];

/// The bar's picker for SEND_WHEN.
fn send_when_picker(ui: &mut egui::Ui, ns: &str) {
    let on = at_once(ui.ctx());
    let (_, word, tip) = SEND_WHEN.iter().find(|(a, _, _)| *a == on).copied().unwrap_or(SEND_WHEN[0]);
    egui::ComboBox::from_id_salt(("agent-send-when", ns))
        .width(118.0)
        .selected_text(RichText::new(word).size(11.5))
        .show_ui(ui, send_when_rows)
        .response
        .on_hover_text(tip);
}

/// SEND_WHEN as menu rows: the picker's, and the phone's ⋯.
fn send_when_rows(ui: &mut egui::Ui) {
    let mut on = at_once(ui.ctx());
    for (a, word, tip) in SEND_WHEN {
        ui.selectable_value(&mut on, a, word).on_hover_text(tip);
    }
    set_at_once(ui.ctx(), on);
}

#[cfg(test)]
mod tests {
    #[test]
    fn the_same_message_twice_in_a_moment_is_one_run() {
        let last = ("its still under a 5xx".to_owned(), 1000.0);
        assert!(is_repeat(&last, "its still under a 5xx", false, 1004.0));
        assert!(is_repeat(&last, "  Its still  under a 5xx ", false, 1010.0), "case and spacing aside");
        assert!(!is_repeat(&last, "its still under a 5xx", false, 1031.0), "after DUP_SECS it is a new ask");
        assert!(!is_repeat(&last, "its still under a 502", false, 1001.0), "a changed word sends");
        assert!(!is_repeat(&(String::new(), 0.0), "", false, 1.0), "nothing sent yet");
    }

    /// The same picture sent again minutes later is one run; another is not.
    #[test]
    fn the_same_files_again_are_one_run() {
        let said = |f: &str| with_attachments("Here are some files for this domain.", &[format!("/d/x.ndexr.io/supporting_docs/{f}")]);
        let last = (said("a.png"), 1000.0);
        assert!(is_repeat(&last, &said("a.png"), true, 1537.0));
        assert!(!is_repeat(&last, &said("b.png"), true, 1005.0), "another file");
        assert!(!is_repeat(&last, &said("a.png"), true, 1601.0), "after DUP_FILES_SECS");
        assert!(!is_repeat(&last, &said("a.png"), false, 1100.0), "Resend, which carries no files of its own");
    }

    /// A send whose answer was lost finds its run in the thread.
    #[test]
    fn a_lost_answer_finds_the_run_it_started() {
        let t = |id: &str, prompt: &str, at: i64, by: &str| super::AgentTurn { id: id.into(), prompt: prompt.into(), at, by: by.into(), ..Default::default() };
        let turns = [t("old", "fix it", 100, ""), t("r1", "[brief]\n---\nfix it in /srv/x/a.png", 5000, ""), t("r2", "other", 5010, "")];
        assert_eq!(begun(&turns, "fix it in /home/sam/a.png", 4990, &[]), Some("r1".into()), "a path respelled");
        assert_eq!(begun(&turns, "fix it in /home/sam/a.png", 4990, &["r1".into()]), None, "another send's run");
        assert_eq!(begun(&turns[..1], "fix it", 4990, &[]), None, "said long before");
        assert_eq!(begun(&[t("r3", "fix it", 5000, "ann")], "fix it", 4990, &[]), None, "someone else's");
        assert_eq!(begun(&turns, "never sent", 4990, &[]), None);
    }

    /// A reply's decision line becomes the card: its question and options.
    #[test]
    fn a_decision_line_is_found_with_its_options() {
        let ev = |t: &str| vec![super::AgentEvent { kind: "text".into(), text: t.into() }];
        let r = "Deploys failed twice.\n\n**DECISION:** Dig into the image build now, or wait for exec? [Dig in now] [Wait for exec]\n";
        assert_eq!(super::decision_in(&ev(r)), Some(("Dig into the image build now, or wait for exec?".into(), vec!["Dig in now".into(), "Wait for exec".into()])));
        assert_eq!(super::decision_in(&ev("DECISION NEEDED: post it today?")), Some(("post it today?".into(), vec![])));
        assert_eq!(super::decision_in(&ev("Nothing to decide here.")), None);
    }
    /// What setup chose is what a new session starts on; anything not in the
    /// menus is ignored, never passed on as a model or a mode.
    #[test]
    fn setup_defaults_reach_a_new_session() {
        use super::*;
        set_defaults("gpt-5.5", "supervised");
        let p = AgentPane::default();
        assert_eq!((p.model.as_str(), p.mode), ("gpt-5.5", "supervised"));
        set_defaults("rm -rf /", "root");
        let p = AgentPane::default();
        assert_eq!((p.model.as_str(), p.mode), ("gpt-5.5", "supervised"), "unknown values leave the defaults as they were");
        let prefs = crate::ui::setup::Prefs { autonomy: "manual".into(), provider: "claude".into(), ..Default::default() };
        prefs.apply();
        let p = AgentPane::default();
        assert_eq!((p.model.as_str(), p.mode), (models::FIRST, "plan"), "Manual proposes and changes nothing");
        set_defaults("", "");
        assert!(known("local:qwen3.5-9b") && !known("local:"));
        assert!(usable("local:qwen3.5-9b", false) && !usable("local:qwen3.5-9b", true) && usable(models::FIRST, true), "a saved local model gives way where there is no model server");
    }
    use super::*;

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_turn_says_when_it_was_sent() {
        // 2026-11-08 17:23:15 UTC and later the same day, then a day and a year on.
        let at = 1_794_158_595;
        assert_eq!(sent_at(at, at + 600).0, "17:23 UTC");
        assert_eq!(sent_at(at, at + 86_400).0, "Nov 8 · 17:23 UTC");
        assert_eq!(sent_at(at, at + 400 * 86_400).0, "Nov 8, 2026 · 17:23 UTC");
        assert_eq!(sent_at(at, at + 600).1, "sent Nov 8, 2026 at 17:23 UTC - 10 min ago");
        assert_eq!(sent_at(951_782_400, 951_782_400).0, "00:00 UTC", "2000-02-29, a leap day");
        assert_eq!(sent_at(951_782_400, 951_782_400 + 86_400).0, "Feb 29 · 00:00 UTC");
    }

    #[test]
    fn chip_names_stay_short_and_keep_the_extension() {
        assert_eq!(chip_name("IMG_8117.png"), "IMG_8117.png");
        let long = chip_name("a-screenshot-with-a-very-long-name.png");
        assert!(long.chars().count() <= 18 && long.ends_with("….png"), "{long}");
        assert!(chip_name("no_extension_but_far_too_long_to_show").chars().count() <= 18);
    }

    #[test]
    fn attachments_are_named_to_the_agent_and_kept_out_of_the_bubble() {
        let p = with_attachments("summarise these", &["/d/x.ndexr.io/supporting_docs/a.pdf".to_owned()]);
        assert!(p.starts_with("summarise these\n\nAttached to this message") && p.ends_with("\n- /d/x.ndexr.io/supporting_docs/a.pdf"));
        assert_eq!(with_attachments("plain", &[]), "plain");
        assert_eq!(shown_prompt(&with_console(&p, "> x")), "summarise these");
    }

    #[test]
    fn a_large_paste_never_reaches_the_box_and_a_small_one_does() {
        let (small, big) = ("a line".to_owned(), "é".repeat(PASTE_TEXT_LIMIT));
        let mut ev = vec![egui::Event::Paste(small.clone()), egui::Event::Paste(big.clone()), egui::Event::Text("x".into())];
        assert_eq!(large_pastes(&mut ev), vec![big.clone()]);
        assert_eq!(ev, vec![egui::Event::Paste(small), egui::Event::Text("x".into())]);
        // Cut between characters, never inside one.
        assert_eq!(head_of(&big, 5), "éé");
        assert_eq!(head_of("ab", 5), "ab");
    }

    #[test]
    fn a_paste_can_be_sent_once_it_lands_or_fails() {
        let mut a = Attached { text: Some("words".into()), ..Default::default() };
        assert!(a.uploading() && !a.ready());
        a.error = Some("offline".into());
        assert!(!a.uploading() && a.ready(), "its words go in the message");
        a = Attached { path: Some("/d/supporting_docs/p.txt".into()), ..a };
        assert!(a.ready());
        // A picture that failed has nothing to send.
        assert!(!Attached { error: Some("offline".into()), ..Default::default() }.ready());
    }

    #[test]
    fn a_bubble_drops_the_notes_that_are_for_the_agent() {
        let said = format!("{}\n\nfix the header <spoken>and the cove one</spoken>", crate::ui::agent::spoken::NOTE);
        assert_eq!(shown_prompt(&said), "fix the header <spoken>and the cove one</spoken>");
        let listen = "(Said aloud in Cove while I keep talking - the last minute, transcribed. Do what you can.)\n\n<spoken>the cove one</spoken>";
        assert_eq!(shown_prompt(listen), "<spoken>the cove one</spoken>");
        assert_eq!(shown_prompt("(Said aloud by me, typed)"), "(Said aloud by me, typed)");
    }

    #[test]
    fn a_bubble_shows_what_was_typed_not_the_console() {
        assert_eq!(shown_prompt(&with_console("make it blue", "> x")), "make it blue");
        assert_eq!(shown_prompt("old\n\n---\nI am working in the Cove IDE. The end of"), "old");
        assert_eq!(shown_prompt("[This project - from Cove, not typed by the person]\nx.ndexr.io's app is the one in this folder. (AGENTS-shared.md 7b).\n---\nmake the plot blue\n\n---\nI am working in Cove"), "make the plot blue");
        assert_eq!(shown_prompt("  plain  "), "plain");
    }

    #[test]
    fn fenced_blocks_go_to_the_console_they_name() {
        let b = runnable("Try this:\n```r\nsummary(cars)\n```\nor\n```{python}\nprint(1)\n```\n```bash\nml av\n```\n```toml\nx = 1\n```");
        assert_eq!(b.len(), 4);
        assert_eq!(b[0], (Some(Lang::R), "summary(cars)".to_owned()));
        assert_eq!(b[1].0, Some(Lang::Python));
        assert_eq!(b[2], (Some(Lang::Shell), "ml av".to_owned()));
        assert_eq!(b[3].0, None);
    }

    #[test]
    fn a_file_ask_runs_at_its_folder_and_says_how_far_it_reaches() {
        assert_eq!(folder_of("/a/b/c.R"), "/a/b");
        assert_eq!(folder_of("/c.R"), "/");
        let p = ask_prompt("x.ndexr.io", Some("/d/x.ndexr.io/r/plot.R"), "/d/x.ndexr.io", 0, "make it blue");
        assert!(p.contains("Change only this file, /d/x.ndexr.io/r/plot.R") && p.contains("Request: make it blue"));
        // Reach 1.. is the tree's folder, not the file's.
        let p = ask_prompt("x", Some("/d/r/f.R"), "/d", 2, "w");
        assert!(p.contains("Working folder: /d\n") && p.contains("up to 1 level of subfolders"));
        assert!(ask_prompt("x", Some("/d/f.R"), "/d", 1, "w").contains("this folder only"));
        assert!(ask_prompt("x", None, "/d", 3, "w").contains("up to 2 levels"));
        // No file open: never "this file only".
        assert!(ask_prompt("x", None, "/d", 0, "w").contains("this folder only"));
    }


    #[test]
    fn recipes_are_the_short_runnable_blocks_under_their_heading() {
        let doc = "# X\n## Check it\n```bash\nsystemctl --user status x\ncurl -s localhost\n```\n```text\nnot run\n```\n## Long\n```r\n1\n2\n3\n4\n5\n6\n7\n8\n9\n```\n```bash\nndexr refer --to <domain>\n```";
        let r = recipes(doc, "CLAUDE.md");
        assert_eq!(r.len(), 1);
        let u = recipes("## Check it\n```\nsystemctl --user status a\n```\n## Wiring\n```\nbrowser -> nginx\n```", "CLAUDE.md");
        assert_eq!(u.len(), 1);
        assert_eq!(u[0].lang, Lang::Shell);
        assert_eq!(r[0].label, "Check it");
        assert_eq!(r[0].lang, Lang::Shell);
        assert_eq!(r[0].code, "systemctl --user status x\ncurl -s localhost");
    }

    #[test]
    fn an_answer_is_marked_by_what_it_did() {
        let ev = |k: &str, t: &str| AgentEvent { kind: k.into(), text: t.into() };
        assert_eq!(provenance(&[ev("text", "hi")]).marker, None);
        assert_eq!(provenance(&[ev("tool", "Read · /d/x/module.r"), ev("tool", "Grep · plot")]).marker, Some(Marker::Looked));
        let g = provenance(&[ev("tool", "Read · /d/x/CONTEXT.md"), ev("tool", "Edit · /d/x/module.r"), ev("tool", "Edit · /d/x/module.r")]);
        assert_eq!(g.marker, Some(Marker::Grounded));
        assert_eq!(g.changed, vec!["/d/x/module.r".to_owned()]);
        assert_eq!(provenance(&[ev("tool", "Bash · restart it")]).marker, Some(Marker::Unchecked));
        assert_eq!(provenance(&[ev("tool", "Bash · Read every guide doc")]).marker, Some(Marker::Looked));
    }

    #[test]
    fn images_and_pdfs_preview_text_does_not() {
        use crate::api::preview_type;
        assert_eq!(preview_type("/a/Plot.PNG"), Some("image/png"));
        assert_eq!(preview_type("/a/paper.pdf"), Some("application/pdf"));
        assert_eq!(preview_type("/a/logo.svg"), Some("image/svg+xml"));
        assert_eq!(preview_type("/a/module.r"), None);
        assert_eq!(preview_type("/a/Makefile"), None);
    }
}

/// Why Paste did not paste, in words to act on. Safari's own was "The
/// request is not allowed by the user agent or the platform in the current
/// context, possibly because the user denied permission" (operator's iPhone,
/// 2026-12-02): it means the small Paste bubble the phone shows after the tap
/// was not tapped.
fn paste_words(e: &str) -> String {
    let l = e.to_ascii_lowercase();
    if l.contains("not allowed") || l.contains("denied") || l.contains("notallowed") {
        "Paste needs your OK: tap Paste, then the small Paste bubble your phone shows above it".into()
    } else if l.contains("does not let a page read") {
        "This browser does not let Cove read the clipboard: type it, or use the mic".into()
    } else {
        format!("Paste: {e}")
    }
}

#[cfg(test)]
mod paste_words_tests {
    #[test]
    fn safaris_refusal_says_what_to_do() {
        let safari = "The request is not allowed by the user agent or the platform in the current context, possibly because the user denied permission.";
        assert!(super::paste_words(safari).starts_with("Paste needs your OK"));
        assert_eq!(super::paste_words("boom"), "Paste: boom");
    }
}

#[cfg(test)]
mod default_order_tests {
    use super::pick_default;

    #[test]
    fn internal_then_their_own_and_a_choice_wins() {
        let q = || Some("local:qwen".to_owned());
        assert_eq!(pick_default("", q()), "local:qwen", "internal first");
        assert_eq!(pick_default("", None), crate::project::models::FIRST, "their own Claude");
        assert_eq!(pick_default("gpt-5.5", q()), "gpt-5.5", "the person's default wins everywhere");
        assert!(!super::known("credit:haiku"), "Cove credit is gone: an old saved default falls back to Automatic");
    }
}


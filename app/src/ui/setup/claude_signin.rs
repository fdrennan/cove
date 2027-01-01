//! Sign in to Claude with no Terminal in sight (Freddy, 2027-01-01: "setting
//! up claude through terminal is very hard on mobile ... url should open or
//! allow user to open with a different account without actually seeing the
//! terminal").
//!
//! `claude setup-token` still does the work, in a terminal of its own that is
//! never drawn (term.rs SIGN_IN): this reads the sign-in link off its screen
//! for a button, types the code the person pastes into an ordinary field, and
//! hands the token it prints to setup, which connects it. A phone that reloads
//! the tab while Claude's page is open comes back to the same sign-in.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{self, RichText};

use crate::api::Query;
use crate::backend::Backend;
use crate::ui::ide::term::{self, TermPane};
use crate::ui::kit::{links, paste, spinner::Spinner, theme};

/// Claude Code installed if it is missing, then its sign-in. `type -P`, not
/// `command -v`: the Terminal's RC defines a `claude` shell function while
/// Claude Code is missing (term.rs), and `command -v` is true for a function,
/// so the install was skipped (2026-11-27).
const SETUP_TOKEN: &str = "unset -f claude 2>/dev/null; type -P claude >/dev/null || [ -x \"$HOME/.local/bin/claude\" ] || curl -fsSL https://claude.ai/install.sh | bash; PATH=\"$HOME/.local/bin:$PATH\" claude setup-token";

/// Wide, so the link and the token each sit on one row; tall, so what Claude
/// Code's installer prints does not push them off.
const SIZE: (u16, u16) = (60, 500);
/// The code Claude's page gives is checked in a second or two.
const CHECK_SECS: f64 = 45.0;
/// An install on a slow line, then the sign-in page.
const LINK_SECS: f64 = 240.0;
const PASTE: &str = "claude-code";

/// The line typed: it says when it starts and when it ends, so nothing an
/// earlier run left on the screen is read as this one's. The quotes keep the
/// typed line itself from reading as either.
fn line(run: u64) -> String {
    format!("clear; echo cove-\"signin\" {run}; {SETUP_TOKEN}; echo cove-\"signin\" {run} ended")
}

/// What the hidden screen says.
#[derive(Debug, PartialEq, Default)]
struct Read {
    link: Option<String>,
    token: Option<String>,
    /// Claude did not take the code.
    refused: bool,
    /// Claude Code stopped, and the last thing it said.
    ended: Option<String>,
    /// Waiting for a code.
    waiting: bool,
}

/// `run`'s part of the screen; None until its line has started.
fn read(rows: &[String], cols: u16, run: Option<u64>) -> Option<Read> {
    let (from, end) = match run {
        Some(n) => {
            let start = format!("cove-signin {n}");
            let end = format!("cove-signin {n} ended");
            let from = rows.iter().rposition(|r| r.trim_end() == start)? + 1;
            (from, rows.iter().rposition(|r| r.trim_end() == end))
        }
        None => (0, None),
    };
    let rows = &rows[from..end.filter(|e| *e >= from).unwrap_or(rows.len())];
    let has = |t: &str| rows.iter().any(|r| r.contains(t));
    Some(Read {
        link: term::signin_link_in(rows, cols),
        token: term::oauth_token_in(rows, cols),
        refused: has("Press Enter to retry") || has("OAuth error"),
        ended: end.map(|_| rows.iter().rev().map(|r| r.trim()).find(|r| !r.is_empty() && !r.contains("sk-ant-")).unwrap_or_default().chars().take(200).collect()),
        waiting: has("Paste code here"),
    })
}

/// The code as Claude's page gives it, and nothing that a terminal would take
/// for a key press: a copied line end or an escape.
fn clean(code: &str) -> String {
    code.chars().filter(|c| c.is_ascii_graphic()).collect()
}

/// A whole code, `code#state`: connects as it is pasted, with no second tap.
fn whole(code: &str) -> bool {
    clean(code).split_once('#').is_some_and(|(a, b)| a.len() >= 20 && b.len() >= 20)
}

#[derive(Debug, PartialEq, Clone, Default)]
enum Step {
    /// The hidden terminal is starting, or Claude Code is being installed.
    #[default]
    Starting,
    /// The page can be opened, and the code is awaited.
    Code(String),
    /// A code was sent.
    Checking,
    /// It stopped, and why.
    Failed(String),
}

#[derive(Debug, PartialEq)]
pub enum Act {
    Retry,
    Other,
    Send,
    Close,
    Done,
}

/// How the connect of a found token stands, which setup does.
pub enum Connect<'a> {
    No,
    Checking,
    Refused(&'a str),
    Yes,
}

#[derive(Default)]
pub struct SignIn {
    pub on: bool,
    /// The token, once Claude Code has printed it.
    pub token: Option<String>,
    pane: Option<TermPane>,
    /// The old terminal is gone, so a new one may start.
    cleared: Arc<AtomicBool>,
    /// This run's number, once its line is typed. 0: one found going.
    run: Option<u64>,
    step: Step,
    since: f64,
    opened: bool,
    code: String,
    /// Why there is a new page to open.
    again: bool,
}

impl SignIn {
    /// Begin, or take up the one this person left at Claude's page.
    pub fn start(ctx: &egui::Context) -> Self {
        SignIn { on: true, cleared: Arc::new(AtomicBool::new(true)), since: now(ctx), ..Default::default() }
    }

    /// Afresh: the hidden terminal is ended first, so the new link is the only one.
    fn restart(&mut self, backend: &Backend, ctx: &egui::Context) {
        let cleared = self.end(backend, ctx);
        *self = SignIn { cleared, ..Self::start(ctx) };
    }

    /// End the hidden terminal; the flag is set once it has gone. On a server
    /// older than this (one shared terminal) the program is stopped instead.
    fn end(&mut self, backend: &Backend, ctx: &egui::Context) -> Arc<AtomicBool> {
        let gone = Arc::new(AtomicBool::new(false));
        let g = gone.clone();
        backend.query(Query::TermKill { id: term::SIGN_IN }, ctx, move |_: Result<bool, String>| g.store(true, Ordering::Relaxed));
        gone
    }

    pub fn close(&mut self, backend: &Backend, ctx: &egui::Context) {
        if let Some(p) = self.pane.as_mut().filter(|p| p.started() && p.id() != term::SIGN_IN) {
            p.ctrl_c();
            p.pump(backend, ctx);
        }
        self.end(backend, ctx);
        remember(false);
        *self = SignIn::default();
    }

    /// One frame of the hidden terminal: what it says now.
    pub fn tick(&mut self, backend: &Backend, ctx: &egui::Context) {
        if self.token.is_some() || matches!(self.step, Step::Failed(_)) {
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(300));
        if !self.cleared.load(Ordering::Relaxed) {
            return;
        }
        let pane = self.pane.get_or_insert_with(|| TermPane::hidden(term::SIGN_IN, SIZE));
        pane.pump(backend, ctx);
        if let Some(e) = pane.error().filter(|e| e.contains("has ended")) {
            self.step = Step::Failed(e);
            return;
        }
        let at = now(ctx);
        if pane.started() {
            let (rows, cols) = pane.screen_rows();
            if self.run.is_none() {
                // Left at Claude's page and come back to: carry on with it.
                if pane.id() == term::SIGN_IN && read(&rows, cols, None).is_some_and(|r| r.waiting && r.link.is_some() && !r.refused) {
                    self.run = Some(0);
                } else {
                    let n = 1 + (at * 1000.0) as u64;
                    self.run = Some(n);
                    if pane.id() == term::SIGN_IN {
                        pane.type_line(&line(n));
                    } else {
                        pane.interrupt_then_line(&line(n));
                    }
                }
            }
            if let Some(r) = read(&rows, cols, self.run.filter(|n| *n != 0)) {
                self.take(r, at);
            }
        }
        let limit = if self.step == Step::Checking { CHECK_SECS } else { LINK_SECS };
        if !matches!(self.step, Step::Code(_)) && self.token.is_none() && at - self.since > limit {
            self.step = Step::Failed(if self.step == Step::Checking { "Claude did not answer about that code." } else { "Claude's sign-in page did not come." }.into());
        }
        if self.step == Step::Failed(REFUSED.into()) {
            // A code works once and for its own page only: the next page, at once.
            self.restart(backend, ctx);
            self.again = true;
        }
    }

    fn take(&mut self, r: Read, at: f64) {
        if r.token.is_some() {
            self.token = r.token;
            remember(false);
        } else if r.refused {
            self.step = Step::Failed(REFUSED.into());
        } else if let Some(said) = r.ended {
            self.step = Step::Failed(if said.is_empty() { "Claude Code stopped.".into() } else { said });
        } else if let (Some(link), true) = (r.link, self.step != Step::Checking) {
            if self.step == Step::Starting {
                self.since = at;
            }
            self.step = Step::Code(link);
        }
    }

    fn send(&mut self, ctx: &egui::Context) {
        let code = clean(&std::mem::take(&mut self.code));
        if let (Some(p), false) = (self.pane.as_mut(), code.is_empty()) {
            p.type_then_enter(&code);
            self.step = Step::Checking;
            self.since = now(ctx);
            self.again = false;
        }
    }

    /// The dialog's content. Everything the person does here is an ordinary
    /// button or field.
    pub fn draw(&mut self, ui: &mut egui::Ui, connect: Connect<'_>) -> Option<Act> {
        let ctx = ui.ctx().clone();
        let mut act = None;
        ui.spacing_mut().item_spacing.y = 8.0;
        theme::dialog_title(ui, "Sign in to Claude");
        let say = |ui: &mut egui::Ui, t: &str| {
            ui.add(egui::Label::new(RichText::new(t).size(13.5).color(theme::text())).wrap());
        };
        let wait = |ui: &mut egui::Ui, t: &str| {
            ui.horizontal_top(|ui| {
                ui.add(Spinner::new().size(15.0).color(theme::primary()));
                ui.add(egui::Label::new(RichText::new(t).size(13.5).color(theme::text_strong())).wrap());
            });
        };
        let wide = |ui: &mut egui::Ui, on: bool, t: &str| {
            let w = ui.available_width();
            ui.add_enabled(on, theme::primary_button(t).min_size(egui::vec2(w, 44.0))).clicked()
        };
        let secs = now(&ctx) - self.since;
        match (&connect, self.token.is_some(), self.step.clone()) {
            (Connect::Yes, ..) => {
                say(ui, "✓ Connected. Your agent now runs on this Claude account.");
                if wide(ui, true, "Done") {
                    act = Some(Act::Done);
                }
            }
            (Connect::Refused(why), true, _) => {
                say(ui, &format!("Claude signed you in, but the account could not be connected: {why}"));
                if wide(ui, true, "Sign in again") {
                    act = Some(Act::Retry);
                }
            }
            (_, true, _) => wait(ui, "Signed in. Connecting your agent…"),
            (_, _, Step::Starting) => {
                if self.again {
                    say(ui, AGAIN);
                }
                wait(ui, if secs > 15.0 { "Getting Claude's sign-in page. The first time on a server Cove installs Claude Code, which takes a minute or two." } else { "Getting Claude's sign-in page…" });
            }
            (_, _, Step::Checking) => wait(ui, "Checking your code with Claude…"),
            (_, _, Step::Failed(why)) => {
                say(ui, "The sign-in stopped.");
                say(ui, &why);
                if wide(ui, true, "Start again") {
                    act = Some(Act::Retry);
                }
            }
            (_, _, Step::Code(link)) => {
                if self.again {
                    say(ui, AGAIN);
                }
                say(ui, "1. Open Claude's page and approve. Any Claude Pro or Max account works: it can have a different email from the one you use for Cove.");
                if wide(ui, true, if self.opened { "Open Claude's page again" } else { "Open Claude's sign-in page" }) {
                    self.opened = true;
                    remember(true);
                    links::new_tab(&ctx, &link);
                }
                egui::CollapsingHeader::new(RichText::new("It shows the wrong account").size(13.0).color(theme::text())).id_salt("claude-other").show(ui, |ui| {
                    say(ui, "Copy the link and open it in a private window. Claude asks who you are there, and you sign in with the account you want.");
                    if ui.button("Copy the link").clicked() {
                        ctx.copy_text(link.clone());
                        remember(true);
                    }
                });
                say(ui, "2. Claude gives you a code. Copy it and paste it here.");
                let mut pasted = false;
                match paste::take(PASTE) {
                    Some(Ok(t)) => {
                        self.code = t;
                        pasted = true;
                    }
                    Some(Err(e)) => say(ui, &e),
                    None => {}
                }
                let touch = paste::wanted();
                let mut enter = false;
                ui.horizontal(|ui| {
                    let side = if touch { 78.0 } else { 0.0 };
                    let r = ui.add_sized([(ui.available_width() - side).max(80.0), 40.0], egui::TextEdit::singleline(&mut self.code).id_salt("claude-code").hint_text("Your code").font(egui::FontId::monospace(14.0)).vertical_align(egui::Align::Center));
                    pasted |= r.changed();
                    enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if touch {
                        let b = ui.add_sized([70.0, 40.0], egui::Button::new("Paste"));
                        paste::place(&ctx, PASTE, b.rect);
                    }
                });
                let any = !clean(&self.code).is_empty();
                if wide(ui, any, "Connect") || (enter && any) || (pasted && whole(&self.code)) {
                    act = Some(Act::Send);
                }
            }
        }
        if !matches!(connect, Connect::Yes) {
            ui.horizontal_wrapped(|ui| {
                if ui.button("Other ways to connect").clicked() {
                    act = Some(Act::Other);
                }
                if ui.button("Close").clicked() {
                    act = Some(Act::Close);
                }
            });
        }
        act
    }

    /// What `draw` was told, done here when it is the sign-in's own.
    pub fn act(&mut self, act: Option<Act>, backend: &Backend, ctx: &egui::Context) -> Option<Act> {
        match act? {
            Act::Send => self.send(ctx),
            Act::Retry => self.restart(backend, ctx),
            a => return Some(a),
        }
        None
    }
}

const REFUSED: &str = "refused";
const AGAIN: &str = "Claude did not take that code: it may be cut short, used or from an earlier page. Here is a new page to open.";

fn now(ctx: &egui::Context) -> f64 {
    ctx.input(|i| i.time)
}

/// Claude's page is open in another tab. A phone may drop Cove's tab
/// meanwhile, and the reload then opens this again (`left`).
#[cfg(target_arch = "wasm32")]
fn remember(on: bool) {
    if let Some(s) = storage() {
        let _ = if on { s.set_item(KEY, &js_sys::Date::now().to_string()) } else { s.remove_item(KEY) };
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn remember(_: bool) {}

/// A sign-in left at Claude's page by this tab in the last 15 minutes. Asked once.
#[cfg(target_arch = "wasm32")]
pub fn left() -> bool {
    let at = storage().and_then(|s| s.get_item(KEY).ok().flatten()).and_then(|t| t.parse::<f64>().ok());
    remember(false);
    at.is_some_and(|t| js_sys::Date::now() - t < 15.0 * 60e3)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn left() -> bool {
    false
}

#[cfg(target_arch = "wasm32")]
const KEY: &str = "cove-claude-signin";

#[cfg(target_arch = "wasm32")]
fn storage() -> Option<web_sys::Storage> {
    web_sys::window()?.session_storage().ok()?
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINK: &str = "https://claude.ai/oauth/authorize?code=true&client_id=abc&state=xyz";

    fn rows(t: &str) -> Vec<String> {
        t.lines().map(str::to_owned).collect()
    }

    fn waiting() -> String {
        format!("cove-signin 7\nOpening browser to sign in…\nBrowser didn't open? Use the URL below to sign in (c to copy)\n\n{LINK}\n\n Paste code here if prompted > ")
    }

    #[test]
    fn the_hidden_screen_is_read() {
        // The typed line itself is neither the start nor the end.
        assert_eq!(read(&rows(&format!("$ {}", line(7))), 500, Some(7)), None);
        let r = read(&rows(&waiting()), 500, Some(7)).unwrap();
        assert_eq!((r.link.as_deref(), r.waiting, r.refused, &r.ended), (Some(LINK), true, false, &None));
        // An earlier run's refusal is not this one's.
        let r = read(&rows(&format!("OAuth error: x\nPress Enter to retry\n{}", waiting())), 500, Some(7)).unwrap();
        assert!(!r.refused);
        let r = read(&rows("cove-signin 7\n✘ OAuth error: That code wasn't accepted.\n Press Enter to retry"), 500, Some(7)).unwrap();
        assert!(r.refused);
        let r = read(&rows("cove-signin 7\ncurl: (6) Could not resolve host: claude.ai\ncove-signin 7 ended\n$ "), 500, Some(7)).unwrap();
        assert_eq!(r.ended.as_deref(), Some("curl: (6) Could not resolve host: claude.ai"));
        // The token is found though the program has ended, and is never in the words.
        let t = format!("sk-ant-oat01-{}", "a".repeat(95));
        let r = read(&rows(&format!("cove-signin 7\n{t}\ncove-signin 7 ended")), 500, Some(7)).unwrap();
        assert_eq!((r.token.as_deref(), r.ended.as_deref()), (Some(t.as_str()), Some("")));
    }

    #[test]
    fn a_code_is_cleaned_and_a_whole_one_known() {
        assert_eq!(clean(" ab\x1b[c\r\n#d\x03 "), "ab[c#d");
        let c = format!("{}#{}\n", "a".repeat(43), "b".repeat(43));
        assert!(whole(&c) && !whole("abc#def") && !whole(&"a".repeat(80)));
    }

    /// Every state fits a 320-point phone, and the code field sends.
    #[test]
    fn it_fits_a_phone() {
        let long = "No space left on device while installing Claude Code into the home folder of this account";
        for step in [Step::Starting, Step::Code(LINK.into()), Step::Checking, Step::Failed(long.into())] {
            let ctx = egui::Context::default();
            theme::apply(&ctx);
            let mut s = SignIn { step: step.clone(), again: true, ..Default::default() };
            let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(320.0, 568.0));
            let mut used = egui::Rect::NOTHING;
            for _ in 0..3 {
                let mut out = ctx.run_ui(egui::RawInput { screen_rect: Some(screen), ..Default::default() }, |ui| {
                    let c = ui.ctx().clone();
                    used = theme::dialog(&c, "t").show(&c, |ui| {
                        ui.set_width(theme::dialog_width(&c, 440.0));
                        assert_eq!(s.draw(ui, Connect::No), None);
                    }).response.rect;
                });
                out.textures_delta.clear();
            }
            assert!(screen.contains_rect(used), "{step:?}: {used:?}");
        }
    }

    /// The whole way with the real Claude Code, up to a made-up code being
    /// refused and a new page coming by itself. Run by hand, in a throwaway
    /// HOME with BROWSER=/bin/true: `--ignored the_real_sign_in`.
    #[test]
    #[ignore = "needs the network and Claude Code"]
    fn the_real_sign_in() {
        let (ctx, backend) = (egui::Context::default(), Backend::Local);
        let t0 = std::time::Instant::now();
        let mut s = SignIn::start(&ctx);
        let mut until = |s: &mut SignIn, what: &str, ok: &dyn Fn(&SignIn) -> bool| {
            let from = t0.elapsed().as_secs_f64();
            while !ok(s) {
                let time = t0.elapsed().as_secs_f64();
                assert!(time - from < 90.0, "{what}: {:?}", s.step);
                let mut out = ctx.run_ui(egui::RawInput { time: Some(time), ..Default::default() }, |ui| s.tick(&backend, ui.ctx()));
                out.textures_delta.clear();
                std::thread::sleep(std::time::Duration::from_millis(50));
            }
            println!("{what}: {:.1} s", t0.elapsed().as_secs_f64() - from);
        };
        let link = |s: &SignIn| if let Step::Code(l) = &s.step { Some(l.clone()) } else { None };
        until(&mut s, "the page", &|s| link(s).is_some());
        let first = link(&s).unwrap();
        // The tab reloaded: the same sign-in is taken up, not a new one.
        s = SignIn::start(&ctx);
        until(&mut s, "taken up again", &|s| link(s).is_some());
        assert_eq!((link(&s), s.run), (Some(first.clone()), Some(0)));
        s.code = format!("{}#{}", "a".repeat(43), "b".repeat(43));
        s.send(&ctx);
        assert_eq!(s.step, Step::Checking);
        until(&mut s, "refused, and a new page", &|s| s.again && link(s).is_some());
        assert_ne!(link(&s).unwrap(), first);
        s.close(&backend, &ctx);
        std::thread::sleep(std::time::Duration::from_secs(1));
    }
}

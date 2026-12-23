//! Go live: this window to YouTube, Twitch or any RTMP server, and what is on
//! screen while a recording or a stream runs (host/broadcast.rs; operator,
//! 2026-12-22: "focus on building into cove streaming and recording for
//! youtube/twitch"). Linux desktop only: it grabs Cove's own X11 window.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::egui::{self, RichText};

use crate::host::broadcast::{self, fan::State, keys, Cast, Plan, Rate, Sound, Target};
use crate::ui::kit::icons::{ctl, Glyph};
use crate::ui::kit::{bar, theme};

/// Which places, and how: kept between starts (app.rs Saved).
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Prefs {
    pub youtube: bool,
    pub twitch: bool,
    pub server: bool,
    /// Twitch's own test: it takes the stream and shows it to nobody.
    pub twitch_test: bool,
    /// 720p at 3 Mbit/s instead of 1080p at 6.
    pub small: bool,
    /// Into ~/Videos/Cove as well.
    pub keep: bool,
}

impl Default for Prefs {
    fn default() -> Prefs {
        Prefs { youtube: false, twitch: false, server: false, twitch_test: false, small: false, keep: true }
    }
}

type Slot<T> = Arc<Mutex<Option<T>>>;

#[derive(Default)]
pub struct GoLive {
    pub open: bool,
    asked: bool,
    keys: Slot<keys::Keys>,
    /// What is typed: YouTube's key, Twitch's, the server and its key.
    draft: [String; 4],
    note: Slot<Result<String, String>>,
    pub cast: Option<Cast>,
    /// Hide screen, pressed by the person.
    hidden: bool,
    muted: bool,
}

/// Follows one cast frame by frame: covered while something private shows, and
/// grabbed again when the window has settled at a new size.
#[derive(Default)]
pub struct Tend {
    size: Option<egui::Vec2>,
    moved: Option<f64>,
}

impl Tend {
    pub fn tend(&mut self, cast: &Cast, private: bool, by_hand: bool, ctx: &egui::Context) {
        // Pressed: everything not yet sent goes. By itself: the second in
        // which the private thing appeared.
        cast.hide(private || by_hand, if by_hand { broadcast::DELAY } else { Duration::from_secs(1) });
        let (size, t) = (ctx.content_rect().size() * ctx.pixels_per_point(), ctx.input(|i| i.time));
        match self.size {
            Some(s) if (s - size).abs().max_elem() < 1.0 => {
                if self.moved.is_some_and(|m| t - m > 0.6) {
                    self.moved = None;
                    cast.refit();
                }
            }
            Some(_) => (self.size, self.moved) = (Some(size), Some(t)),
            None => self.size = Some(size),
        }
        ctx.request_repaint_after(Duration::from_millis(400));
    }
}

/// A file whose text is a secret by its name: never recorded or streamed.
pub fn secret_file(path: &str) -> bool {
    let name = path.rsplit('/').next().unwrap_or(path).to_ascii_lowercase();
    name == ".env" || name.starts_with(".env.") || name.ends_with(".env") || name.starts_with("id_rsa") || name.starts_with("id_ed25519") || [".pem", ".key", ".p12", ".pfx"].iter().any(|e| name.ends_with(e)) || matches!(name.as_str(), ".renviron" | ".netrc" | ".pgpass" | "credentials" | "credentials.json" | "secrets.toml" | "stream-keys.json")
}

/// A place's state in a word, with whether it is in trouble.
fn word(s: &State) -> (String, bool) {
    match s {
        State::Connecting => ("connecting".into(), false),
        State::On => ("live".into(), false),
        State::Retrying(why) => (format!("reconnecting: {why}"), true),
        State::Failed(why) => (format!("stopped: {why}. Check the stream key."), true),
        State::Ended => ("ended".into(), false),
    }
}

/// ~/Videos/… for the home folder's files.
fn home_short(p: &std::path::Path) -> String {
    match std::env::var_os("HOME").and_then(|h| p.strip_prefix(h).ok().map(|r| r.display().to_string())) {
        Some(r) => format!("~/{r}"),
        None => p.display().to_string(),
    }
}

impl GoLive {
    fn read(&mut self, ctx: &egui::Context) {
        if std::mem::replace(&mut self.asked, true) {
            return;
        }
        let (slot, ctx) = (self.keys.clone(), ctx.clone());
        std::thread::spawn(move || {
            *slot.lock().unwrap() = Some(keys::load());
            ctx.request_repaint();
        });
    }

    fn save(&mut self, k: keys::Keys, ctx: &egui::Context) {
        let (slot, note, ctx) = (self.keys.clone(), self.note.clone(), ctx.clone());
        *note.lock().unwrap() = None;
        std::thread::spawn(move || {
            let r = keys::save(&k);
            if r.is_ok() {
                *slot.lock().unwrap() = Some(k);
            }
            *note.lock().unwrap() = Some(r);
            ctx.request_repaint();
        });
    }

    /// Covered by hand.
    pub fn hidden(&self) -> bool {
        self.hidden
    }

    /// The bar while live: how it goes in words, and Hide. Before: Go live.
    pub fn control(&mut self, ui: &mut egui::Ui) {
        let Some(c) = &self.cast else {
            if bar::button(ui, &ctl::GO_LIVE, bar::Weight::Icon).clicked() {
                self.open = true;
            }
            return;
        };
        let sinks = c.sinks();
        let to: Vec<_> = sinks.iter().filter(|(n, _)| n != "Recording").collect();
        let (bad, on) = (to.iter().find(|(_, s)| word(s).1), to.iter().filter(|(_, s)| *s == State::On).count());
        let words = match bad {
            Some((n, State::Failed(_))) => format!("{n} stopped"),
            Some((n, _)) => format!("{n} reconnecting"),
            None if on == 0 => "connecting".into(),
            None => to.iter().filter(|(_, s)| *s == State::On).map(|(n, _)| n.as_str()).collect::<Vec<_>>().join(" + "),
        };
        // Covered by itself, or by hand: said here, since only the audience
        // would see it otherwise.
        let words = if c.hidden() { format!("{words} · screen hidden") } else { words };
        let c = if self.hidden { &ctl::SHOW_SCREEN } else { &ctl::HIDE_SCREEN };
        if bar::toggle(ui, c, self.hidden, bar::Weight::Secondary).clicked() {
            self.hidden = !self.hidden;
        }
        let elapsed = self.cast.as_ref().map(Cast::elapsed).unwrap_or_default();
        if bar::live(ui, Glyph::Broadcast, &format!("Live {elapsed} · {words}"), "how each stream is going, the microphone, and End stream", bar::Weight::Primary).clicked() {
            self.open = !self.open;
        }
    }

    /// `window`: Cove's X11 window. Some(text): something to tell the person.
    pub fn show(&mut self, ctx: &egui::Context, window: Option<u64>, prefs: &mut Prefs, sound: &mut Sound) -> Option<String> {
        let mut say = None;
        if let Some(why) = self.cast.as_ref().and_then(|c| c.check().err()) {
            self.end();
            say = Some(why);
        }
        if !self.open {
            return say;
        }
        self.read(ctx);
        let mut open = true;
        egui::Window::new(if self.cast.is_some() { "Live" } else { "Go live" })
            .id(egui::Id::new("cove-go-live"))
            .order(egui::Order::Foreground)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(520.0)
            .pivot(egui::Align2::CENTER_TOP)
            .default_pos(ctx.content_rect().center_top() + egui::vec2(0.0, 64.0))
            .frame(egui::Frame::window(&ctx.global_style()).fill(theme::bg()).stroke(egui::Stroke::new(1.0, theme::pane_brd())).corner_radius(12).inner_margin(egui::Margin::same(18)))
            .show(ctx, |ui| {
                ui.set_width(ui.available_width().min(520.0));
                ui.spacing_mut().item_spacing.y = 8.0;
                // An empty box has an edge to see.
                ui.visuals_mut().widgets.inactive.bg_stroke = egui::Stroke::new(1.0, theme::text());
                if self.cast.is_some() {
                    self.running(ui, &mut say);
                } else if let Some(why) = self.before(ui, ctx, window, prefs, sound) {
                    say = Some(why);
                }
            });
        self.open &= open;
        say
    }

    fn end(&mut self) -> Option<std::path::PathBuf> {
        (self.hidden, self.muted) = (false, false);
        self.cast.take().and_then(Cast::stop)
    }

    fn running(&mut self, ui: &mut egui::Ui, say: &mut Option<String>) {
        let Some(c) = &self.cast else { return };
        for (name, s) in c.sinks() {
            let (mut w, bad) = word(&s);
            if name == "Recording" {
                w = match &s {
                    State::On => c.path.as_ref().map(|p| format!("saving to {}", home_short(p))).unwrap_or_default(),
                    State::Failed(why) => format!("stopped: {why}"),
                    _ => "starting".into(),
                };
            }
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(name).strong().color(theme::text_strong()));
                theme::state_mark(ui, match s { State::Failed(_) => theme::State::Failed, _ if bad => theme::State::Attention, State::On => theme::State::Good, _ => theme::State::Active }, &w);
            });
        }
        if let Some(s) = c.sound() {
            ui.label(format!("Sound: {s}"));
        }
        if c.sound().is_some_and(|s| s.starts_with("mic")) && ui.checkbox(&mut self.muted, "Mute the microphone").changed() {
            c.mute(self.muted);
        }
        ui.checkbox(&mut self.hidden, "Hide the screen and all sound");
        ui.add_space(4.0);
        if ui.add(theme::primary_button("End stream")).clicked() {
            let saved = self.end();
            self.open = false;
            *say = Some(saved.map_or("Stream ended".into(), |p| format!("Stream ended. Saved {}", home_short(&p))));
        }
    }

    fn before(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, window: Option<u64>, prefs: &mut Prefs, sound: &mut Sound) -> Option<String> {
        ui.label("This Cove window goes out, about 4 seconds behind you. Nothing else on your screen does.");
        let Some(mut k) = self.keys.lock().unwrap().clone() else {
            ui.add(crate::ui::kit::spinner::Spinner::new());
            return None;
        };
        let mut save = false;
        for (i, (name, on, kept, page)) in [
            ("YouTube", &mut prefs.youtube, k.youtube.clone(), "https://www.youtube.com/live_dashboard"),
            ("Twitch", &mut prefs.twitch, k.twitch.clone(), "https://dashboard.twitch.tv/settings/stream"),
            ("Another server", &mut prefs.server, k.server.clone(), ""),
        ]
        .into_iter()
        .enumerate()
        {
            ui.separator();
            ui.horizontal(|ui| {
                ui.checkbox(on, RichText::new(name).strong().color(theme::text_strong()));
                if !kept.is_empty() {
                    ui.label(if i == 2 { format!("✓ {kept}") } else { "✓ key kept".into() });
                    if ui.button("Forget").clicked() {
                        match i {
                            0 => k.youtube.clear(),
                            1 => k.twitch.clear(),
                            _ => (k.server, k.server_key) = Default::default(),
                        }
                        save = true;
                    }
                }
            });
            if !*on {
                continue;
            }
            if i == 1 {
                ui.checkbox(&mut prefs.twitch_test, "Test: Twitch takes the stream and shows it to nobody");
            }
            if !kept.is_empty() {
                continue;
            }
            ui.horizontal(|ui| {
                if i == 2 {
                    ui.add(egui::TextEdit::singleline(&mut self.draft[2]).hint_text("rtmps://server/app").desired_width(190.0));
                }
                let d = if i == 2 { 3 } else { i };
                ui.add(egui::TextEdit::singleline(&mut self.draft[d]).password(true).hint_text("stream key").desired_width(if i == 2 { 130.0 } else { 230.0 }));
                let ready = !self.draft[i].trim().is_empty();
                if ui.add_enabled(ready, egui::Button::new("Keep it")).clicked() {
                    let mut take = |n: usize| std::mem::take(&mut self.draft[n]).trim().to_owned();
                    match i {
                        0 => k.youtube = take(0),
                        1 => k.twitch = take(1),
                        _ => (k.server, k.server_key) = (take(2), take(3)),
                    }
                    save = true;
                }
                if !page.is_empty() && ui.link("Where is my key?").on_hover_text(page).clicked() {
                    ctx.open_url(egui::OpenUrl::new_tab(page));
                }
            });
        }
        ui.separator();
        ui.horizontal(|ui| {
            ui.radio_value(&mut prefs.small, false, "1080p, 6 Mbit/s");
            ui.radio_value(&mut prefs.small, true, "720p, 3 Mbit/s");
        });
        ui.horizontal(|ui| {
            ui.checkbox(&mut sound.mic, "Microphone");
            ui.checkbox(&mut sound.computer, "Computer sound");
            ui.checkbox(&mut prefs.keep, "Save a recording too");
        });
        ui.label("Credentials, the Account page and files like .env are covered by themselves. A secret printed in a console is not: use Hide screen.");
        if save {
            self.save(k.clone(), ctx);
        }
        match self.note.lock().unwrap().as_ref() {
            Some(Ok(t)) => {
                ui.label(format!("✓ {t}"));
            }
            Some(Err(t)) => {
                ui.label(RichText::new(format!("✕ {t}")).strong().color(theme::text_strong()));
            }
            None => {}
        }
        let to = targets(prefs, &k);
        let rate = if prefs.small { 3000 } else { 6000 } * to.len() as u32;
        ui.horizontal(|ui| {
            let go = ui.add_enabled(!to.is_empty() && window.is_some(), theme::primary_button("Go live")).clicked();
            ui.label(if to.is_empty() { "Pick a place and keep its stream key first.".to_owned() } else { format!("Uses {} Mbit/s of your upload.", rate / 1000) });
            if go {
                let plan = Plan {
                    window: window?,
                    canvas: if prefs.small { (1280, 720) } else { (1920, 1080) },
                    rate: Rate::Constant(if prefs.small { 3000 } else { 6000 }),
                    sound: *sound,
                    file: prefs.keep,
                    to,
                };
                match Cast::start(plan) {
                    Ok(c) => {
                        self.cast = Some(c);
                        self.open = false;
                    }
                    Err(e) => return Some(e),
                }
            }
            None
        })
        .inner
    }
}

fn targets(p: &Prefs, k: &keys::Keys) -> Vec<Target> {
    let twitch = format!("{}{}", k.twitch, if p.twitch_test { "?bandwidthtest=true" } else { "" });
    [
        (p.youtube && !k.youtube.is_empty(), "YouTube", keys::YOUTUBE, k.youtube.clone()),
        (p.twitch && !k.twitch.is_empty(), "Twitch", keys::TWITCH, twitch),
        (p.server && !k.server.is_empty(), "Server", k.server.as_str(), k.server_key.clone()),
    ]
    .into_iter()
    .filter(|t| t.0)
    .map(|(_, name, url, key)| Target { name: name.into(), url: url.into(), key })
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_picked_place_with_a_key_is_sent_to() {
        let k = keys::Keys { twitch: "live_1".into(), ..Default::default() };
        let t = targets(&Prefs { youtube: true, twitch: true, twitch_test: true, ..Default::default() }, &k);
        assert_eq!(t.len(), 1);
        assert_eq!((t[0].name.as_str(), t[0].key.as_str()), ("Twitch", "live_1?bandwidthtest=true"));
        assert!(targets(&Prefs::default(), &k).is_empty());
    }

    #[test]
    fn a_secret_is_known_by_its_file() {
        for p in ["/p/.env", "/p/.env.local", "/p/prod.env", "/k/server.pem", "/h/.aws/credentials", "/h/.Renviron"] {
            assert!(secret_file(p), "{p}");
        }
        for p in ["/p/environment.R", "/p/keys.md", "/p/app.env.md"] {
            assert!(!secret_file(p), "{p}");
        }
    }
}

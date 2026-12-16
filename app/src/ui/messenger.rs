//! Messages: messenger.ndexr.io's app, integrated inside Cove (operator,
//! 2026-12-02: "we need to make sure messenger is integrated inside cove").
//! Its four tabs (chats.rs, people.rs, requests.rs, referrals.rs), its look
//! (look.rs) and its rail, carried over from messenger's src/app.rs; its
//! questions go to Cove's own server (Query::Messenger -> host/messenger), not
//! to messenger.ndexr.io, which is to be retired.

pub(crate) mod chats;
pub(crate) mod look;
pub(crate) mod media;
pub(crate) mod people;
pub(crate) mod referrals;
pub(crate) mod requests;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui;

use crate::api::messenger::{Done, Inbox, Query};
use crate::backend::Backend;
use crate::ui::kit::icons::Glyph;
/// Seconds between inbox polls while Messages is open.
const POLL: f64 = 3.0;

pub type Slot<T> = Arc<Mutex<Option<Result<T, String>>>>;

/// The way to Cove's server, cloned into every screen.
#[derive(Clone)]
pub struct Net {
    backend: Backend,
    ctx: egui::Context,
    note: Arc<Mutex<Option<(String, bool, f64)>>>,
    /// Set by a write that took: the inbox reloads next frame.
    pub dirty: Arc<AtomicBool>,
}

impl Net {
    pub fn ask<T: serde::de::DeserializeOwned + Send + 'static>(&self, q: &Query, done: impl FnOnce(Result<T, String>) + Send + 'static) {
        let ctx = self.ctx.clone();
        self.backend.query(crate::api::Query::Messenger { ask: q.clone() }, &self.ctx, move |r: Result<T, String>| {
            done(r);
            ctx.request_repaint();
        });
    }
    /// Ask, and keep the answer in `slot`.
    pub fn load<T: serde::de::DeserializeOwned + Send + 'static>(&self, q: &Query, slot: &Slot<T>) {
        let slot = slot.clone();
        self.ask(q, move |r| *slot.lock().unwrap() = Some(r));
    }

    /// A line at the foot of Messages: `ok` false for a failure.
    pub fn say(&self, msg: String, ok: bool) {
        *self.note.lock().unwrap() = Some((msg, ok, self.ctx.input(|i| i.time)));
        self.ctx.request_repaint();
    }

    /// A write: say how it went, reload the inbox if it took, then `then`.
    pub fn act(&self, q: &Query, then: impl FnOnce(&Done) + Send + 'static) {
        let (note, dirty, ctx) = (self.note.clone(), self.dirty.clone(), self.ctx.clone());
        self.ask(q, move |r: Result<Done, String>| {
            let d = r.unwrap_or_else(|e| Done { ok: false, msg: e });
            if !d.msg.is_empty() || !d.ok {
                *note.lock().unwrap() = Some((d.msg.clone(), d.ok, ctx.input(|i| i.time)));
            }
            if d.ok {
                dirty.store(true, Ordering::Relaxed);
            }
            then(&d);
        });
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    Chats,
    People,
    Requests,
    Referrals,
}

impl Tab {
    const ALL: [Tab; 4] = [Tab::Chats, Tab::People, Tab::Requests, Tab::Referrals];
    fn label(self) -> &'static str {
        match self {
            Tab::Chats => "Chats",
            Tab::People => "People",
            Tab::Requests => "Requests",
            Tab::Referrals => "Referrals",
        }
    }
}

/// What every tab reads: the last inbox, and which chat it was asked for.
pub struct Shared {
    pub net: Net,
    pub inbox: Slot<(String, Inbox)>,
    /// The open chat: a username, `#<id>` for a group, or "".
    pub chat: String,
    /// A screen asks to change tab (People -> Chats on "Message").
    pub go: Option<Tab>,
}

impl Shared {
    /// Open a chat and fetch it now rather than at the next poll.
    pub fn open(&mut self, chat: &str) {
        self.chat = chat.to_owned();
        self.go = Some(Tab::Chats);
        self.net.dirty.store(true, Ordering::Relaxed);
    }

    /// The inbox, if one has come back.
    pub fn inbox(&self) -> Option<Inbox> {
        self.inbox.lock().unwrap().as_ref().and_then(|r| r.as_ref().ok()).map(|(_, i)| i.clone())
    }

    /// The open chat's messages, when the inbox was asked for this chat.
    pub fn thread(&self) -> Vec<crate::api::messenger::Message> {
        self.inbox.lock().unwrap().as_ref().and_then(|r| r.as_ref().ok()).filter(|(c, _)| *c == self.chat).map(|(_, i)| i.chat.clone()).unwrap_or_default()
    }

    pub fn error(&self) -> Option<String> {
        self.inbox.lock().unwrap().as_ref().and_then(|r| r.as_ref().err().cloned())
    }
}


pub struct Messenger {
    /// The rail's "More" was pressed: app.rs opens the earlier window.
    pub more: bool,
    close: bool,
    tab: Tab,
    shared: Shared,
    polled: f64,
    chats: chats::Chats,
    people: people::People,
    referrals: referrals::Referrals,
    requests: requests::Requests,
}

impl Messenger {
    pub fn new(ctx: &egui::Context, backend: Backend) -> Self {
        let net = Net { backend, ctx: ctx.clone(), note: Default::default(), dirty: Arc::new(AtomicBool::new(true)) };
        Messenger {
            more: false,
            close: false,
            tab: Tab::Chats,
            shared: Shared { net, inbox: Default::default(), chat: String::new(), go: None },
            polled: f64::NEG_INFINITY,
            chats: chats::Chats::default(),
            people: people::People::default(),
            referrals: referrals::Referrals::default(),
            requests: requests::Requests::opening(None),
        }
    }

    /// Open on a tab (and, on Chats, a conversation): what a link or the
    /// toolbar asks for.
    pub fn go(&mut self, tab: Tab, chat: &str) {
        self.tab = tab;
        if tab == Tab::Chats && !chat.is_empty() {
            self.shared.open(chat);
        }
    }

    /// The badge's count: unread chats and invitations, and requests that
    /// wait on this person (an admin: on the team).
    pub fn unread(&self) -> i64 {
        self.shared.inbox().map_or(0, |i| i.people.iter().map(|p| p.unread).sum::<i64>() + i.groups.iter().filter(|g| !g.member).count() as i64 + i.requests)
    }

    /// Keep the inbox current while closed too, slower, for the badge.
    pub fn tick(&mut self, ctx: &egui::Context, open: bool) {
        let now = ctx.input(|i| i.time);
        if !open && now - self.polled < 30.0 && !self.shared.net.dirty.load(Ordering::Relaxed) {
            return;
        }
        self.poll(ctx);
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        if self.shared.net.dirty.swap(false, Ordering::Relaxed) || now - self.polled > POLL {
            self.polled = now;
            let (slot, chat) = (self.shared.inbox.clone(), self.shared.chat.clone());
            self.shared.net.ask(&Query::Inbox { chat: chat.clone() }, move |r: Result<Inbox, String>| {
                *slot.lock().unwrap() = Some(r.map(|i| (chat, i)));
            });
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(POLL));
    }

    fn toast(&self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let mut g = self.shared.net.note.lock().unwrap();
        let Some((msg, ok, at)) = g.clone() else { return };
        if now - at > 4.0 {
            *g = None;
            return;
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(250));
        egui::Area::new(egui::Id::new("toast")).anchor(egui::Align2::CENTER_BOTTOM, egui::vec2(0.0, -96.0)).order(egui::Order::Foreground).show(ctx, |ui| {
            egui::Frame::new()
                .fill(if ok { look::bubble() } else { look::bad() }).stroke(egui::Stroke::new(1.0, look::line()))
                .corner_radius(20.0)
                .inner_margin(egui::Margin::symmetric(18, 10))
                .show(ui, |ui| ui.label(egui::RichText::new(msg).color(if ok { look::text() } else { look::on_accent() })));
        });
    }

    /// Each tab's glyph, its count and the count's fill.
    fn tab_marks(inbox: Option<&Inbox>, waiting: i64) -> [(Tab, Glyph, i64, egui::Color32); 4] {
        let unread: i64 = inbox.map_or(0, |i| i.people.iter().map(|p| p.unread).sum::<i64>() + i.groups.iter().filter(|g| !g.member).count() as i64);
        let online = inbox.map_or(0, |i| i.people.iter().filter(|p| p.live).count() as i64);
        let (requests, admin) = inbox.map_or((0, false), |i| (i.requests, i.admin));
        Tab::ALL.map(|t| match t {
            Tab::Chats => (t, Glyph::Chat, unread, look::accent()),
            Tab::People => (t, Glyph::Person, online, look::live()),
            Tab::Requests => (t, Glyph::Logs, requests, if admin { look::bad() } else { look::live() }),
            Tab::Referrals => (t, Glyph::Forward, waiting, look::warn()),
        })
    }

    /// A phone: the tabs across the top, each a full-height touch target,
    /// and the close at the end. The 72 pt rail took a fifth of the screen
    /// and the window ran off both sides (operator's iPhone, 2026-12-16).
    fn strip(&mut self, ui: &mut egui::Ui, inbox: Option<&Inbox>) {
        let marks = Self::tab_marks(inbox, self.referrals.waiting());
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            let close_w = 44.0;
            let each = ((ui.available_width() - close_w) / marks.len() as f32 - 2.0).max(44.0);
            for (t, icon, n, fill) in marks {
                let (rect, r) = ui.allocate_exact_size(egui::vec2(each, 52.0), egui::Sense::click());
                let on = self.tab == t;
                ui.painter().rect_filled(rect.shrink(3.0), 10.0, if on { look::picked() } else { look::rail() });
                if on {
                    // Picked: a bar under it and bold words, not only a fill (colour blind).
                    ui.painter().rect_filled(egui::Rect::from_min_size(rect.left_bottom() + egui::vec2(10.0, -4.0), egui::vec2(rect.width() - 20.0, 3.0)), 1.5, look::accent());
                }
                let c = rect.center() - egui::vec2(0.0, 8.0);
                crate::ui::kit::icons::paint(ui.painter(), egui::Rect::from_center_size(c, egui::vec2(20.0, 20.0)), icon, if on { look::accent() } else { look::muted() });
                ui.painter().text(rect.center_bottom() - egui::vec2(0.0, 13.0), egui::Align2::CENTER_CENTER, t.label(), egui::FontId::proportional(11.5), if on { look::text() } else { look::muted() });
                if n > 0 {
                    look::paint_badge(ui, rect.right_top() + egui::vec2(-14.0, 12.0), n, fill);
                }
                if r.clicked() {
                    self.tab = t;
                }
            }
            if ui.add(egui::Button::new(egui::RichText::new("✕").size(18.0)).frame(false).min_size(egui::vec2(close_w, 52.0))).clicked() {
                self.close = true;
            }
        });
    }

    /// The icon rail on the left: one button a tab, the viewer at the foot.
    fn rail(&mut self, ui: &mut egui::Ui, inbox: Option<&Inbox>) {
        ui.add_space(6.0);
        ui.vertical_centered(|ui| {
            if ui.add(egui::Button::new(egui::RichText::new("✕").size(16.0)).frame(false).min_size(egui::vec2(40.0, 32.0))).on_hover_text("close Messages · Esc").clicked() {
                self.close = true;
            }
        });
        ui.add_space(4.0);
        ui.vertical_centered(|ui| {
            for (t, icon, n, fill) in Self::tab_marks(inbox, self.referrals.waiting()) {
                let (rect, r) = ui.allocate_exact_size(egui::vec2(56.0, 56.0), egui::Sense::click());
                let on = self.tab == t;
                let bg = if on { look::picked() } else if r.hovered() { look::hover() } else { look::rail() };
                ui.painter().rect_filled(rect.shrink(4.0), 12.0, bg);
                let c = rect.center() - egui::vec2(0.0, 7.0);
                crate::ui::kit::icons::paint(ui.painter(), egui::Rect::from_center_size(c, egui::vec2(22.0, 22.0)), icon, if on { look::accent() } else { look::muted() });
                ui.painter().text(rect.center_bottom() - egui::vec2(0.0, 12.0), egui::Align2::CENTER_CENTER, t.label(), egui::FontId::proportional(10.5), if on { look::accent() } else { look::muted() });
                if n > 0 {
                    look::paint_badge(ui, rect.right_top() + egui::vec2(-12.0, 12.0), n, fill);
                }
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.tab = t;
                }
                ui.add_space(4.0);
            }
        });
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
            ui.add_space(14.0);
            // What has not moved over from Cove's earlier Messages yet.
            if ui.add(egui::Button::new(egui::RichText::new("More").size(12.0)).frame(false)).on_hover_text("privacy, files, shares, connections and handing a request to Exec - in Cove's earlier Messages window").clicked() {
                self.more = true;
            }
            ui.add_space(6.0);
            match inbox {
                Some(i) if !i.me.is_empty() => {
                    let who = format!("Signed in as {}{}", i.me, if i.admin { " · ndexr admin" } else { "" });
                    look::avatar(ui, &i.me, 38.0, true).on_hover_text(who);
                }
                Some(_) => {
                    ui.hyperlink_to("Name?", "https://console.ndexr.io/").on_hover_text("Pick a username at console.ndexr.io so people can find you");
                }
                None => {}
            }
        });
    }

    /// Messages, in the space it is given (app.rs puts it in a window).
    /// Whether its close (✕) was pressed.
    pub fn ui(&mut self, root: &mut egui::Ui) -> bool {
        let ctx = &root.ctx().clone();
        self.poll(ctx);
        let inbox = self.shared.inbox();
        if look::narrow(root) {
            egui::Panel::top("rail-strip")
                .resizable(false)
                .frame(egui::Frame::new().fill(look::rail()).inner_margin(egui::Margin::symmetric(4, 4)).stroke(egui::Stroke::new(1.0, look::line())))
                .show(root, |ui| self.strip(ui, inbox.as_ref()));
        } else {
            egui::Panel::left("rail")
                .resizable(false)
                .exact_size(72.0)
                .frame(egui::Frame::new().fill(look::rail()).stroke(egui::Stroke::new(1.0, look::line())))
                .show(root, |ui| self.rail(ui, inbox.as_ref()));
        }
        if let Some(e) = self.shared.error() {
            egui::Panel::top("problem").frame(egui::Frame::new().fill(look::bad().gamma_multiply(0.18)).inner_margin(egui::Margin::symmetric(16, 10))).show(root, |ui| {
                ui.horizontal(|ui| {
                    ui.label(egui::RichText::new(e).color(look::bad()));
                    if ui.link("Sign in at console.ndexr.io").clicked() {
                        ui.ctx().open_url(egui::OpenUrl::new_tab("https://console.ndexr.io/?next=cove"));
                    }
                });
            });
        }
        egui::CentralPanel::default().frame(egui::Frame::new().fill(look::canvas())).show(root, |ui| match self.tab {
            Tab::Chats => self.chats.ui(ui, &mut self.shared),
            Tab::People => self.people.ui(ui, &mut self.shared),
            Tab::Referrals => self.referrals.ui(ui, &self.shared),
            Tab::Requests => self.requests.ui(ui, &mut self.shared),
        });
        if let Some(t) = self.shared.go.take() {
            self.tab = t;
        }
        self.toast(ctx);
        std::mem::take(&mut self.close)
    }
}

/// Where a page address lands: `#ada` opens that chat, `#group/7` a group,
/// `#/people`, `#/requests` and `#/referrals` those tabs, `#request/12` one request.
pub fn route(hash: &str) -> (Tab, String) {
    let h = hash.trim_start_matches('#').trim();
    match h {
        "/people" => return (Tab::People, String::new()),
        "/referrals" => return (Tab::Referrals, String::new()),
        "/requests" => return (Tab::Requests, String::new()),
        _ => {}
    }
    if let Some(id) = h.strip_prefix("request/") {
        return (Tab::Requests, id.parse::<i64>().map(|n| n.to_string()).unwrap_or_default());
    }
    let chat = match h.strip_prefix("group/") {
        Some(id) if id.parse::<i64>().is_ok() => format!("#{id}"),
        Some(_) => String::new(),
        None if h.chars().all(|c| c.is_alphanumeric() || "._-".contains(c)) => h.to_owned(),
        None => String::new(),
    };
    (Tab::Chats, chat)
}

#[cfg(test)]
mod tests {
    #[test]
    fn links_open_chats() {
        use super::{route, Tab};
        assert!(route("#ada") == (Tab::Chats, "ada".into()));
        assert!(route("#group/7") == (Tab::Chats, "#7".into()));
        assert!(route("#group/x") == (Tab::Chats, String::new()));
        assert!(route("") == (Tab::Chats, String::new()));
        assert!(route("#<script>") == (Tab::Chats, String::new()));
        assert!(route("#/people") == (Tab::People, String::new()));
        assert!(route("#/referrals") == (Tab::Referrals, String::new()));
        assert!(route("#/requests") == (Tab::Requests, String::new()));
        assert!(route("#request/12") == (Tab::Requests, "12".into()));
        assert!(route("#request/x") == (Tab::Requests, String::new()));
    }
}

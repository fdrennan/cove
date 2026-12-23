//! Requests: what people ask the ndexr team for (the platform's `complaints`,
//! the Request button on every site, Help › Send a request in Cove). A person
//! files one and follows its thread; an admin sees everyone's, answers, moves
//! them along and opens the fix in exec. The list on the left, the open
//! request's thread on the right, as Chats is laid out.

use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use eframe::egui::{self, Color32, FontId, Frame, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use crate::api::messenger::{self as api, Message, Query, Request};
use super::{Shared, Slot};
use super::chats::{back_button, bubble, day_chip, send_button, Look};
use super::look;

const NARROW: f32 = 760.0;
const LIST_W: f32 = 400.0;
const ROW_H: f32 = 86.0;
/// Seconds between reloads while the tab is open.
const RELOAD: f64 = 10.0;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Filter {
    /// For an admin: waiting on the team. For anyone: answers they have not read.
    Waiting,
    #[default]
    Open,
    Done,
    All,
}

pub struct Requests {
    view: Slot<api::Requests>,
    loaded: f64,
    want: bool,
    /// An admin sees everyone's; set from the first answer.
    all: Option<bool>,
    filter: Filter,
    find: String,
    open: Option<i64>,
    draft: String,
    seen: HashSet<i64>,
    /// An answer or a filing is with the platform (its R takes seconds).
    busy: Arc<AtomicBool>,
    composing: bool,
    new_domain: String,
    new_what: String,
    new_trying: String,
    new_blocked: bool,
}

impl Default for Requests {
    fn default() -> Self {
        Requests {
            view: Default::default(),
            loaded: f64::NEG_INFINITY,
            want: true,
            all: None,
            filter: Filter::Open,
            find: String::new(),
            open: None,
            draft: String::new(),
            seen: HashSet::new(),
            busy: Default::default(),
            composing: false,
            new_domain: "cove.ndexr.io".into(),
            new_what: String::new(),
            new_trying: String::new(),
            new_blocked: false,
        }
    }
}

fn status_colour(s: &str) -> Color32 {
    match s {
        "open" => look::warn(),
        "working" => look::accent(),
        "resolved" => look::live(),
        _ => look::muted(),
    }
}

fn status_word(s: &str) -> &'static str {
    match s {
        "open" => "Open",
        "working" => "Working on it",
        "resolved" => "Done",
        "wontfix" => "Closed",
        _ => "Sent",
    }
}

impl Requests {
    /// The tab, with request `open` showing (a `#request/<id>` link).
    pub fn opening(open: Option<i64>) -> Self {
        Requests { open, ..Default::default() }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, s: &mut Shared) {
        let now = ui.input(|i| i.time);
        if self.want || now - self.loaded > RELOAD {
            self.want = false;
            self.loaded = now;
            s.net.load(&Query::Requests { all: self.all.unwrap_or(true) }, &self.view);
        }
        ui.ctx().request_repaint_after(std::time::Duration::from_secs_f64(RELOAD));
        let view = match self.view.lock().unwrap().clone() {
            Some(Ok(v)) => v,
            Some(Err(e)) => {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| ui.colored_label(look::bad(), e));
                return;
            }
            None => {
                ui.add_space(40.0);
                ui.vertical_centered(|ui| ui.add(crate::ui::kit::spinner::Spinner::new()));
                return;
            }
        };
        if self.all.is_none() {
            self.all = Some(view.admin);
            if view.admin {
                self.filter = Filter::Waiting;
            }
        }
        let inbox_now = s.inbox().map(|i| i.now).unwrap_or_default();
        let off = look::offset_minutes();
        if ui.available_width() < NARROW {
            let fill = if self.open.is_some() || self.composing { look::canvas() } else { look::pane() };
            egui::CentralPanel::default().frame(Frame::new().fill(fill)).show(ui, |ui| {
                if self.composing {
                    self.compose(ui, s, &view, true);
                } else if self.open.is_some() {
                    self.thread(ui, s, &view, &inbox_now, off, true);
                } else {
                    if let Some(q) = self.list(ui, &view, &inbox_now, off) {
                        self.send(s, q);
                    }
                }
            });
            return;
        }
        let closed = egui::Panel::left("request_list")
            .resizable(false)
            .exact_size(LIST_W)
            .frame(Frame::new().fill(look::pane()).stroke(Stroke::new(1.0, look::line())))
            .show(ui, |ui| self.list(ui, &view, &inbox_now, off))
            .inner;
        if let Some(q) = closed {
            self.send(s, q);
        }
        egui::CentralPanel::default().frame(Frame::new().fill(look::canvas())).show(ui, |ui| {
            if self.composing {
                self.compose(ui, s, &view, false);
            } else {
                self.thread(ui, s, &view, &inbox_now, off, false);
            }
        });
    }

    // ── The list ─────────────────────────────────────────────────────────────

    /// The list, and a status a row's menu asked for (Mark done, Reopen).
    fn list(&mut self, ui: &mut egui::Ui, view: &api::Requests, now: &str, off: i64) -> Option<Query> {
        let mut asked = None;
        let waiting = view.requests.iter().filter(|r| r.unread).count();
        let open = view.requests.iter().filter(|r| matches!(r.status.as_str(), "open" | "working")).count();
        let blocked = view.requests.iter().filter(|r| r.urgency == "blocked" && matches!(r.status.as_str(), "open" | "working")).count();
        Frame::new().inner_margin(Margin { left: 18, right: 14, top: 16, bottom: 8 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Requests").size(24.0).strong().color(look::accent()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if look::primary(ui, "+ New request") {
                        self.composing = true;
                        self.open = None;
                    }
                });
            });
            if view.admin {
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    stat(ui, waiting, "need an answer", if waiting > 0 { look::bad() } else { look::muted() });
                    stat(ui, open, "open", look::warn());
                    stat(ui, blocked, "blocked", if blocked > 0 { look::bad() } else { look::muted() });
                });
            }
            ui.add_space(8.0);
            look::search(ui, &mut self.find, "Search requests, sites, people", false);
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                let w = if view.admin { "Need an answer" } else { "New answers" };
                for (f, label) in [(Filter::Waiting, w), (Filter::Open, "Open"), (Filter::Done, "Done"), (Filter::All, "All")] {
                    if look::chip(ui, self.filter == f, label) {
                        self.filter = f;
                    }
                }
                if view.admin {
                    let all = self.all.unwrap_or(true);
                    if look::chip(ui, !all, "Only mine") {
                        self.all = Some(!all);
                        self.want = true;
                    }
                }
            });
        });
        let needle = self.find.trim().to_lowercase();
        let shown: Vec<&Request> = view
            .requests
            .iter()
            .filter(|r| match self.filter {
                Filter::Waiting => r.unread,
                Filter::Open => matches!(r.status.as_str(), "open" | "working"),
                Filter::Done => matches!(r.status.as_str(), "resolved" | "wontfix"),
                Filter::All => true,
            })
            .filter(|r| needle.is_empty() || [&r.what, &r.trying, &r.domain, &r.who, &r.email].iter().any(|f| f.to_lowercase().contains(&needle)) || r.id.to_string() == needle.trim_start_matches('#'))
            .collect();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for r in &shown {
                let resp = row(ui, self.open == Some(r.id), r, view.admin, now, off);
                if resp.clicked() {
                    self.open = Some(r.id);
                    self.composing = false;
                }
                // Closing one without opening it (operator, 2026-12-18: "need
                // an easier way to close a request").
                if view.admin || r.mine {
                    resp.context_menu(|ui| {
                        for (st, label) in row_moves(&r.status, view.admin) {
                            if ui.button(label).clicked() {
                                asked = Some(Query::RequestStatus { id: r.id, status: st.into() });
                                ui.close();
                            }
                        }
                    });
                }
            }
            if shown.is_empty() {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    let msg = match (self.filter, view.admin) {
                        (Filter::Waiting, true) => "Nothing waiting on the team.",
                        (Filter::Waiting, false) => "No new answers.",
                        _ if view.requests.is_empty() => "No requests yet.",
                        _ => "Nothing here.",
                    };
                    ui.label(RichText::new(msg).size(15.0).color(look::muted()));
                });
            }
        });
        asked
    }

    // ── One request ──────────────────────────────────────────────────────────

    fn thread(&mut self, ui: &mut egui::Ui, s: &mut Shared, view: &api::Requests, now: &str, off: i64, narrow: bool) {
        let Some(r) = self.open.and_then(|id| view.requests.iter().find(|r| r.id == id)).cloned() else {
            welcome(ui, view.admin, &mut self.composing);
            return;
        };
        if r.mine && r.unread && self.seen.insert(r.id) {
            s.net.act(&Query::RequestSeen { id: r.id }, |_| ());
        }
        let busy = self.busy.load(Ordering::Relaxed);
        let moves: Vec<(&str, &str)> = if view.admin {
            [("working", "Working"), ("resolved", "Done"), ("wontfix", "Won't fix"), ("open", "Reopen")].into_iter().filter(|(st, _)| *st != r.status).collect()
        } else if r.mine && r.status != "resolved" {
            vec![("resolved", "Mark done")]
        } else if r.mine {
            vec![("open", "Reopen")]
        } else {
            Vec::new()
        };
        // Exec works on it here in Cove, and its result comes back to this
        // thread (host/messenger.rs fix): never a link out to exec.ndexr.io,
        // the old site (operator, 2026-12-10).
        let live = matches!(r.status.as_str(), "open" | "working");
        // One Cove carries out itself (buying a domain): Approve does it, no
        // agent, so it leads and Fix in exec is not offered (2026-12-17).
        // Only while nobody has acted: once it is working or done, buying
        // again is wrong and Done must be there (#216 sat at "working" with
        // no way to close it, 2026-12-18).
        let approve = view.admin && r.status == "open" && crate::api::messenger::approvable(&r.trying);
        let fixable = view.admin && live && !approve;
        let mut asked: Option<Query> = None;
        let mut actions = |ui: &mut egui::Ui, moves: &[(&str, &str)]| {
            if approve {
                let label = format!("✓ Approve · buy {}", r.domain);
                if ui.add(egui::Button::new(RichText::new(label).size(14.5).strong().color(look::on_accent())).fill(look::accent()).corner_radius(18.0).min_size(egui::vec2(0.0, 34.0)))
                    .on_hover_text("asks the registrar again, buys it for them at the price it says (nothing, when ndexr holds it already), sets it up, tells them, and closes this - no agent")
                    .clicked()
                    && !busy
                {
                    asked = Some(Query::RequestApprove { id: r.id });
                }
            }
            for (st, label) in moves {
                // Beside Approve, Done is the quiet one: approving closes it too.
                let go = if *st == "resolved" && !approve { look::primary(ui, label) } else { look::quiet(ui, label) };
                if go && !busy {
                    asked = Some(Query::RequestStatus { id: r.id, status: (*st).into() });
                }
            }
            if fixable && look::quiet(ui, "Fix in exec") && !busy {
                asked = Some(Query::RequestFix { id: r.id });
            }
        };
        egui::Panel::top("request_head").frame(Frame::new().fill(look::pane()).stroke(Stroke::new(1.0, look::line())).inner_margin(Margin::symmetric(if narrow { 10 } else { 16 }, 10))).show(ui, |ui| {
            ui.horizontal(|ui| {
                if narrow && back_button(ui) {
                    self.open = None;
                }
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
                look::paint_avatar(ui, rect.center(), 42.0, &r.who, false, false);
                // On a phone the title, its pills and the sender wrap in the
                // room left, and the buttons take a row of their own below:
                // drawn right to left beside them, they sat on the title
                // (operator's iPhone, 2026-12-16).
                let title_w = if narrow { ui.available_width() } else { (ui.available_width() - 420.0).max(200.0) };
                ui.vertical(|ui| {
                    ui.set_max_width(title_w);
                    ui.horizontal_wrapped(|ui| {
                        ui.label(RichText::new(format!("#{} · {}", r.id, r.domain)).size(16.5).strong().color(look::text()));
                        pill(ui, status_word(&r.status), status_colour(&r.status));
                        if r.urgency == "blocked" {
                            pill(ui, "blocked", look::bad());
                        }
                    });
                    let who = if r.email.is_empty() { format!("from {}", r.who) } else { format!("from {} · {}", r.who, r.email) };
                    ui.add(egui::Label::new(RichText::new(who).size(13.0).color(look::text())).truncate());
                });
                if !narrow {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        let rev: Vec<(&str, &str)> = moves.iter().rev().copied().collect();
                        actions(ui, &rev);
                    });
                }
            });
            if narrow && (!moves.is_empty() || fixable || approve) {
                ui.add_space(6.0);
                ui.horizontal_wrapped(|ui| actions(ui, &moves));
            }
            ui.add_space(6.0);
            track(ui, &r.status);
        });
        if let Some(q) = asked {
            self.send(s, q);
        }
        let sent = egui::Panel::bottom("request_compose").frame(Frame::new().fill(look::canvas()).inner_margin(Margin::symmetric(16, 12))).show(ui, |ui| {
            if !(r.mine || view.admin) {
                return false;
            }
            let mut go = false;
            ui.horizontal(|ui| {
                Frame::new().fill(look::pane()).stroke(Stroke::new(1.0, look::line())).corner_radius(22.0).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                    let hint = if busy {
                        "Sending…"
                    } else if approve {
                        "Answer them, or write \"approved\" to buy it"
                    } else if view.admin {
                        "Answer as the ndexr team"
                    } else {
                        "Add to your request"
                    };
                    let edit = ui.add(egui::TextEdit::multiline(&mut self.draft).hint_text(hint).frame(Frame::NONE).margin(0.0).desired_rows(1).desired_width(ui.available_width() - 64.0).font(FontId::proportional(15.5)));
                    if edit.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift) {
                        go = true;
                    }
                });
                go |= send_button(ui, !self.draft.trim().is_empty() && !busy);
            });
            go
        });
        if sent.inner && !busy && !self.draft.trim().is_empty() {
            let body = std::mem::take(&mut self.draft);
            self.send(s, Query::RequestPost { id: r.id, body });
        }
        egui::ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
            ui.add_space(12.0);
            day_chip(ui, &format!("{} · {}", look::day_at(&r.created, now, off), look::clock_at(&r.created, off)));
            ui.add_space(6.0);
            // The request itself, as its sender's first message.
            let mut first = r.what.clone();
            if !r.trying.trim().is_empty() {
                first.push_str(&format!("\n\nTrying to: {}", r.trying.trim()));
            }
            if r.n_uploads > 0 {
                first.push_str(&format!("\n\n{} file(s) attached", r.n_uploads));
            }
            bubble(ui, &msg(&r.who, r.mine, &first, &r.created), Look { name: !r.mine, face: false, group: false, ticks: false, tail: true }, off);
            if view.admin && (!r.page_url.is_empty() || !r.upload_dir.is_empty()) {
                ui.add_space(6.0);
                Frame::new().inner_margin(Margin::symmetric(18, 0)).show(ui, |ui| {
                    if !r.page_url.is_empty() {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(RichText::new("Page").size(12.5).color(look::muted()));
                            ui.hyperlink_to(RichText::new(&r.page_url).size(12.5), &r.page_url);
                        });
                    }
                    if !r.upload_dir.is_empty() {
                        ui.label(RichText::new(format!("Uploads: {} in {}/", r.n_uploads, r.upload_dir)).size(12.5).color(look::muted()));
                    }
                });
            }
            ui.add_space(10.0);
            let mut last_day = look::day_at(&r.created, now, off);
            for (i, m) in r.messages.iter().enumerate() {
                let day = look::day_at(&m.at, now, off);
                if day != last_day {
                    day_chip(ui, &day);
                    ui.add_space(6.0);
                    last_day = day;
                }
                if m.kind == "status" {
                    day_chip(ui, &format!("{} · {}", status_word(&m.body), if m.mine { "you".to_owned() } else { m.who.clone() }));
                    ui.add_space(8.0);
                    continue;
                }
                let first_of_run = i == 0 || r.messages[i - 1].who != m.who || r.messages[i - 1].kind != "message";
                let who = if m.team && !m.mine { format!("{} · ndexr team", m.who) } else { m.who.clone() };
                bubble(ui, &msg(&who, m.mine, &m.body, &m.at), Look { name: first_of_run && !m.mine, face: false, group: false, ticks: false, tail: first_of_run }, off);
                ui.add_space(6.0);
            }
            if r.messages.iter().all(|m| !m.team) && !view.admin {
                ui.add_space(6.0);
                day_chip(ui, "The ndexr team has been told. Their answer shows here.");
            }
            ui.add_space(8.0);
        });
    }

    /// Send a write; R behind it takes seconds, so the box says so meanwhile.
    fn send(&mut self, s: &Shared, q: Query) {
        self.busy.store(true, Ordering::Relaxed);
        let busy = self.busy.clone();
        s.net.act(&q, move |_| busy.store(false, Ordering::Relaxed));
        self.want = true;
    }

    // ── A new request ────────────────────────────────────────────────────────

    fn compose(&mut self, ui: &mut egui::Ui, s: &mut Shared, view: &api::Requests, narrow: bool) {
        let busy = self.busy.load(Ordering::Relaxed);
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(24, 24)).show(ui, |ui| {
                look::column(ui, 640.0, |ui| {
                    ui.horizontal(|ui| {
                        if narrow && back_button(ui) {
                            self.composing = false;
                        }
                        ui.label(RichText::new("New request").size(24.0).strong().color(look::text()));
                    });
                    ui.label(RichText::new("Ask the ndexr team for anything: something broken, something you need. Freddy gets a text, and the answer comes back here and in Cove.").color(look::muted()));
                    ui.add_space(14.0);
                    look::card().show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(RichText::new("About").size(13.0).color(look::muted()));
                        egui::ComboBox::from_id_salt("request_domain").width(ui.available_width()).selected_text(&self.new_domain).show_ui(ui, |ui| {
                            for d in &view.domains {
                                ui.selectable_value(&mut self.new_domain, d.clone(), d);
                            }
                        });
                        ui.add_space(10.0);
                        ui.label(RichText::new("What do you need?").size(13.0).color(look::muted()));
                        ui.add(egui::TextEdit::multiline(&mut self.new_what).hint_text("Say it in your own words").desired_rows(4).desired_width(f32::INFINITY));
                        ui.add_space(10.0);
                        ui.label(RichText::new("What were you trying to do? (optional)").size(13.0).color(look::muted()));
                        ui.add(egui::TextEdit::multiline(&mut self.new_trying).desired_rows(2).desired_width(f32::INFINITY));
                        ui.add_space(10.0);
                        ui.checkbox(&mut self.new_blocked, "I'm blocked: I can't go on until this is fixed");
                        ui.add_space(14.0);
                        ui.horizontal(|ui| {
                            let label = if busy { "Sending…" } else { "Send request" };
                            if look::primary(ui, label) && !busy && !self.new_what.trim().is_empty() {
                                let q = Query::RequestNew { domain: self.new_domain.clone(), what: self.new_what.clone(), trying: self.new_trying.clone(), blocked: self.new_blocked };
                                self.busy.store(true, Ordering::Relaxed);
                                let (busy, done, all) = (self.busy.clone(), self.view.clone(), self.all.unwrap_or(true));
                                let net = s.net.clone();
                                s.net.act(&q, move |d| {
                                    busy.store(false, Ordering::Relaxed);
                                    if d.ok {
                                        // The list reloads with the new one in it.
                                        net.load(&Query::Requests { all }, &done);
                                    }
                                });
                                self.new_what.clear();
                                self.new_trying.clear();
                                self.new_blocked = false;
                                self.composing = false;
                                self.filter = Filter::Open;
                            }
                            if look::quiet(ui, "Cancel") {
                                self.composing = false;
                            }
                        });
                    });
                });
            });
        });
    }
}

fn msg(who: &str, mine: bool, body: &str, at: &str) -> Message {
    Message { id: 0, who: who.to_owned(), mine, kind: "text".into(), body: body.to_owned(), at: at.to_owned(), read: false }
}

fn pill(ui: &mut egui::Ui, text: &str, colour: Color32) {
    Frame::new().fill(colour.gamma_multiply(0.14)).corner_radius(10.0).inner_margin(Margin::symmetric(8, 2)).show(ui, |ui| {
        ui.label(RichText::new(text).size(12.5).color(colour));
    });
}

fn stat(ui: &mut egui::Ui, n: usize, label: &str, colour: Color32) {
    Frame::new().fill(look::canvas()).corner_radius(10.0).inner_margin(Margin::symmetric(12, 6)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(n.to_string()).size(20.0).strong().color(colour));
            ui.label(RichText::new(label).size(12.5).color(look::muted()));
        });
    });
}

/// Sent → Working → Done, lit as far as the request has come.
fn track(ui: &mut egui::Ui, status: &str) {
    let reached = match status {
        "open" => 0,
        "working" => 1,
        "resolved" => 2,
        _ => 3,
    };
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width().min(420.0), 26.0), Sense::hover());
    let p = ui.painter();
    let steps = ["Sent", "Working", "Done"];
    let xs: Vec<f32> = (0..3).map(|i| rect.left() + 10.0 + i as f32 * (rect.width() - 20.0) / 2.0).collect();
    let y = rect.top() + 7.0;
    for i in 0..2 {
        let on = reached != 3 && reached > i;
        p.line_segment([Pos2::new(xs[i] + 7.0, y), Pos2::new(xs[i + 1] - 7.0, y)], Stroke::new(2.0, if on { look::live() } else { look::line() }));
    }
    for (i, label) in steps.iter().enumerate() {
        let (fill, text) = match reached {
            3 if i == 2 => (look::muted(), "Closed"),
            3 => (look::line(), *label),
            r if i <= r => (look::live(), *label),
            _ => (look::line(), *label),
        };
        p.circle_filled(Pos2::new(xs[i], y), 6.0, fill);
        let align = [egui::Align2::LEFT_TOP, egui::Align2::CENTER_TOP, egui::Align2::RIGHT_TOP][i];
        let x = [xs[0] - 10.0, xs[1], xs[2] + 10.0][i];
        p.text(Pos2::new(x, y + 9.0), align, text, FontId::proportional(11.0), if fill == look::line() { look::muted() } else { look::text() });
    }
}

/// One request in the list; true when clicked.
/// What a row's right-click offers: close it, or open it again.
fn row_moves(status: &str, admin: bool) -> Vec<(&'static str, &'static str)> {
    match (status, admin) {
        ("open" | "working", true) => vec![("resolved", "✓ Mark done"), ("wontfix", "Won't fix")],
        ("open" | "working", false) => vec![("resolved", "✓ Mark done")],
        _ => vec![("open", "Reopen")],
    }
}

fn row(ui: &mut egui::Ui, open: bool, r: &Request, admin: bool, now: &str, off: i64) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::click());
    let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
    if open {
        ui.painter().rect_filled(rect, 0.0, look::picked());
    } else if resp.hovered() {
        ui.painter().rect_filled(rect, 0.0, look::hover());
    }
    let p = ui.painter();
    // A stripe in the status colour; red when they are blocked.
    let stripe = if r.urgency == "blocked" && matches!(r.status.as_str(), "open" | "working") { look::bad() } else { status_colour(&r.status) };
    p.rect_filled(Rect::from_min_size(rect.min, egui::vec2(4.0, rect.height())), 0.0, stripe);
    look::paint_avatar(ui, Pos2::new(rect.left() + 18.0 + 22.0, rect.top() + 30.0), 44.0, &r.who, false, false);
    let x = rect.left() + 18.0 + 44.0 + 14.0;
    let right = rect.right() - 16.0;
    let when = p.layout_no_wrap(look::when_at(&r.created, now, off), FontId::proportional(12.0), if r.unread { look::accent() } else { look::muted() });
    p.galley(Pos2::new(right - when.size().x, rect.top() + 12.0), when.clone(), look::text());
    let head = if admin { format!("{} · {}", r.who, r.domain) } else { r.domain.clone() };
    let head = p.layout_job(look::one_line(&head, 13.0, look::muted(), right - x - when.size().x - 8.0));
    p.galley(Pos2::new(x, rect.top() + 12.0), head, look::muted());
    let what = p.layout_job(look::one_line(&r.what, 15.5, look::text(), right - x - if r.unread { 22.0 } else { 0.0 }));
    p.galley(Pos2::new(x, rect.top() + 32.0), what, look::text());
    let last = r.messages.iter().rev().find(|m| m.kind == "message").map(|m| format!("{}: {}", m.who, m.body)).unwrap_or_default();
    let tag = format!("#{} · {}{}", r.id, status_word(&r.status), if last.is_empty() { String::new() } else { format!(" · {last}") });
    let tag = p.layout_job(look::one_line(&tag, 13.0, status_colour(&r.status), right - x));
    p.galley(Pos2::new(x, rect.top() + 57.0), tag, look::muted());
    if r.unread {
        p.circle_filled(Pos2::new(right - 5.0, rect.top() + 41.0), 5.0, if admin { look::bad() } else { look::live() });
    }
    p.hline(x..=rect.right(), rect.bottom() - 0.5, Stroke::new(1.0, look::line()));
    resp
}

fn welcome(ui: &mut egui::Ui, admin: bool, composing: &mut bool) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 150.0).max(30.0));
        look::card().inner_margin(Margin::same(32)).corner_radius(20.0).show(ui, |ui| {
            ui.set_width(380.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(if admin { "Requests to the ndexr team" } else { "Ask the ndexr team" }).size(21.0).strong().color(look::text()));
                ui.add_space(4.0);
                let text = if admin {
                    "Everything people asked for, from every site and from Cove. Pick one to answer it, move it along, or have exec fix it: its result is posted back in the request."
                } else {
                    "Something broken, or something you need? Send a request. Freddy gets a text, and the answer comes back here."
                };
                ui.label(RichText::new(text).size(14.5).color(look::muted()));
                ui.add_space(16.0);
                if look::primary(ui, "+ New request") {
                    *composing = true;
                }
            });
        });
    });
}

//! Chats: the conversations on the left (invitations, then everything by its
//! latest message), the open one on the right as bubbles over a soft canvas,
//! with a rounded box to write in. On a narrow screen, one side at a time.

use eframe::egui::{self, Align2, Color32, FontId, Frame, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2};

use crate::api::messenger::{Inbox, Message, Person, Query};
use super::{Shared, Slot};
use super::look;

/// Below this width the list and the conversation take turns.
const NARROW: f32 = 760.0;
const LIST_W: f32 = 400.0;
const ROW_H: f32 = 72.0;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Filter {
    #[default]
    All,
    Unread,
    Groups,
}

#[derive(Default)]
pub struct Chats {
    draft: String,
    find: String,
    asked: String,
    found: Slot<Vec<Person>>,
    filter: Filter,
    /// The "new group" box is open.
    naming: bool,
    group_name: String,
    invite: String,
    inviting: bool,
    /// Usernames matching `invite`, offered under the box as it is typed.
    invite_asked: String,
    invite_found: Slot<Vec<Person>>,
    /// Photos, voice messages and files: sent from the box, shown in bubbles.
    media: super::media::Media,
}

/// One line of the conversation list, groups and people alike.
struct Row {
    key: String,
    title: String,
    last: String,
    last_at: String,
    live: bool,
    unread: i64,
    group: bool,
}

impl Chats {
    pub fn ui(&mut self, ui: &mut egui::Ui, s: &mut Shared) {
        let inbox = s.inbox().unwrap_or_default();
        let off = look::offset_minutes();
        self.media.tick(ui.ctx(), &s.net, &s.chat);
        if !s.chat.is_empty() {
            self.media.take_dropped(ui.ctx());
        }
        self.media.viewer(ui.ctx(), &s.net);
        if ui.available_width() < NARROW {
            if s.chat.is_empty() {
                egui::CentralPanel::default().frame(Frame::new().fill(look::pane())).show(ui, |ui| self.list(ui, s, &inbox, off));
            } else {
                egui::CentralPanel::default().frame(Frame::new().fill(look::canvas())).show(ui, |ui| self.thread(ui, s, &inbox, off, true));
            }
            return;
        }
        egui::Panel::left("chat_list")
            .resizable(false)
            .exact_size(LIST_W)
            .frame(Frame::new().fill(look::pane()).stroke(Stroke::new(1.0, look::line())))
            .show(ui, |ui| self.list(ui, s, &inbox, off));
        egui::CentralPanel::default().frame(Frame::new().fill(look::canvas())).show(ui, |ui| self.thread(ui, s, &inbox, off, false));
    }

    // ── The list ─────────────────────────────────────────────────────────────

    fn list(&mut self, ui: &mut egui::Ui, s: &mut Shared, inbox: &Inbox, off: i64) {
        Frame::new().inner_margin(Margin { left: 18, right: 14, top: 16, bottom: 8 }).show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.label(RichText::new("Chats").size(24.0).strong().color(look::accent()));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let b = ui.add(egui::Button::new(RichText::new("+").size(22.0).color(look::on_accent())).fill(look::accent()).corner_radius(18.0).min_size(Vec2::splat(36.0)));
                    if b.on_hover_text("Start a group").clicked() {
                        self.naming = !self.naming;
                    }
                });
            });
            if self.naming {
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    let e = ui.add(egui::TextEdit::singleline(&mut self.group_name).hint_text("Name the group").desired_width(ui.available_width() - 90.0));
                    let enter = e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if (look::primary(ui, "Create") || enter) && !self.group_name.trim().is_empty() {
                        s.net.act(&Query::GroupNew { name: std::mem::take(&mut self.group_name) }, |_| ());
                        self.naming = false;
                    }
                });
            }
            ui.add_space(8.0);
            look::search(ui, &mut self.find, "Search or start a new chat", false);
            ui.add_space(8.0);
            let unread = inbox.people.iter().filter(|p| p.unread > 0).count();
            let groups = inbox.groups.iter().filter(|g| g.member).count();
            ui.horizontal(|ui| {
                for (f, label) in [(Filter::All, "All".to_owned()), (Filter::Unread, count("Unread", unread)), (Filter::Groups, count("Groups", groups))] {
                    if look::chip(ui, self.filter == f, &label) {
                        self.filter = f;
                    }
                }
            });
        });
        // Every account matching the search, asked as they type.
        let needle = self.find.trim().to_lowercase();
        if needle != self.asked {
            self.asked = needle.clone();
            s.net.load(&Query::Find { text: needle.clone() }, &self.found);
        }
        let mut rows: Vec<Row> = inbox
            .groups
            .iter()
            .filter(|g| g.member)
            .map(|g| Row { key: format!("#{}", g.id), title: g.name.clone(), last: g.last.clone(), last_at: g.last_at.clone(), live: false, unread: 0, group: true })
            .chain(inbox.people.iter().filter(|p| !p.last_at.is_empty() || s.chat == p.username).map(|p| Row {
                key: p.username.clone(),
                title: p.username.clone(),
                last: p.last.clone(),
                last_at: p.last_at.clone(),
                live: p.live,
                unread: p.unread,
                group: false,
            }))
            .filter(|r| match self.filter {
                Filter::All => true,
                Filter::Unread => r.unread > 0,
                Filter::Groups => r.group,
            })
            .filter(|r| needle.is_empty() || r.title.to_lowercase().contains(&needle))
            .collect();
        rows.sort_by(|a, b| b.last_at.cmp(&a.last_at));
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            for g in inbox.groups.iter().filter(|g| !g.member) {
                invitation(ui, s, g.id, &g.name);
            }
            for r in &rows {
                let preview = match (r.last.is_empty(), r.group) {
                    (false, _) => r.last.clone(),
                    (true, true) => "No messages yet · say hello to the group".to_owned(),
                    (true, false) => "No messages yet".to_owned(),
                };
                if row(ui, s.chat == r.key, &r.title, &preview, &look::when_at(&r.last_at, &inbox.now, off), r.live, r.unread, r.group) {
                    s.open(&r.key);
                }
            }
            if !needle.is_empty() {
                let known: Vec<&str> = rows.iter().map(|r| r.key.as_str()).collect();
                let found = self.found.lock().unwrap().clone();
                if let Some(Ok(list)) = found {
                    let others: Vec<&Person> = list.iter().filter(|p| !known.contains(&p.username.as_str())).collect();
                    if !others.is_empty() {
                        section(ui, "Others on ndexr");
                        for p in others {
                            let sub = if p.live { "Online now · start a chat" } else { "Start a chat" };
                            if row(ui, false, &p.username, sub, "", p.live, 0, false) {
                                self.find.clear();
                                s.open(&p.username);
                            }
                        }
                    }
                }
            } else if rows.is_empty() && inbox.groups.is_empty() {
                ui.add_space(30.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("No conversations yet").size(16.0).color(look::text()));
                    ui.label(RichText::new("Search for someone above, or see who is online in People.").color(look::muted()));
                });
            }
        });
    }

    // ── The conversation ─────────────────────────────────────────────────────

    fn thread(&mut self, ui: &mut egui::Ui, s: &mut Shared, inbox: &Inbox, off: i64, narrow: bool) {
        if s.chat.is_empty() {
            welcome(ui, s, &mut self.naming);
            return;
        }
        let gid = s.chat.strip_prefix('#').and_then(|g| g.parse::<i64>().ok());
        let group = gid.and_then(|id| inbox.groups.iter().find(|g| g.id == id));
        let person = inbox.people.iter().find(|p| p.username == s.chat);
        // Header: who, and whether they are here.
        egui::Panel::top("chat_head").frame(Frame::new().fill(look::pane()).stroke(Stroke::new(1.0, look::line())).inner_margin(Margin::symmetric(16, 10))).show(ui, |ui| {
            ui.horizontal(|ui| {
                if narrow && back_button(ui) {
                    s.chat.clear();
                }
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(42.0), Sense::hover());
                let title = group.map_or(s.chat.clone(), |g| g.name.clone());
                look::paint_avatar(ui, rect.center(), 42.0, &title, person.is_some_and(|p| p.live), group.is_some());
                ui.vertical(|ui| {
                    let name = ui.label(RichText::new(&title).size(16.5).strong().color(look::text()));
                    // An admin sees the email on hover, not in the way of the conversation.
                    if let Some(p) = person.filter(|p| !p.email.is_empty()) {
                        name.on_hover_text(&p.email);
                    }
                    let (sub, colour) = match (group, person) {
                        (Some(g), _) => (g.members.join(", "), look::muted()),
                        (None, Some(p)) if p.live => ("online".to_owned(), look::live()),
                        (None, Some(p)) => (seen_line(&p.seen, &inbox.now, off), look::muted()),
                        _ => ("on ndexr".to_owned(), look::muted()),
                    };
                    ui.label(RichText::new(sub).size(13.0).color(colour));
                });
                if let Some(id) = gid {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if self.inviting {
                            let mut who = None;
                            if look::primary(ui, "Invite") && !self.invite.trim().is_empty() {
                                who = Some(self.invite.trim().to_owned());
                            }
                            let edit = ui.add(egui::TextEdit::singleline(&mut self.invite).hint_text("find a username").desired_width(180.0));
                            // Matches as they type, under the box: a click invites.
                            let typed = self.invite.trim().to_lowercase();
                            if typed != self.invite_asked {
                                self.invite_asked = typed.clone();
                                if !typed.is_empty() {
                                    s.net.load(&Query::Find { text: typed.clone() }, &self.invite_found);
                                }
                            }
                            let members = group.map(|g| g.members.clone()).unwrap_or_default();
                            let found = self.invite_found.lock().unwrap().clone();
                            if let (false, Some(Ok(list))) = (typed.is_empty(), found) {
                                let list: Vec<Person> = list.into_iter().filter(|p| !members.contains(&p.username)).take(6).collect();
                                egui::Area::new(egui::Id::new(("invite_matches", id)))
                                    .fixed_pos(edit.rect.left_bottom() + egui::vec2(0.0, 4.0))
                                    .order(egui::Order::Foreground)
                                    .show(ui.ctx(), |ui| {
                                        look::card().inner_margin(Margin::same(6)).show(ui, |ui| {
                                            ui.set_width(220.0);
                                            if list.is_empty() {
                                                ui.label(RichText::new("No username matches").size(13.0).color(look::muted()));
                                            }
                                            for p in &list {
                                                let r = ui.horizontal(|ui| {
                                                    look::avatar(ui, &p.username, 26.0, p.live);
                                                    ui.label(RichText::new(&p.username).color(look::text()));
                                                });
                                                if r.response.interact(Sense::click()).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                                                    who = Some(p.username.clone());
                                                }
                                            }
                                        });
                                    });
                            }
                            if let Some(who) = who {
                                s.net.act(&Query::GroupInvite { id, who }, |_| ());
                                self.invite.clear();
                                self.inviting = false;
                            }
                        } else if look::quiet(ui, "+ Add people") {
                            self.inviting = true;
                        }
                    });
                }
            });
        });
        // Composer: 📎 to attach, a white pill, and send - or the mic when
        // there is nothing to send, as WhatsApp's is.
        let now = ui.input(|i| i.time);
        let chat = s.chat.clone();
        egui::Panel::bottom("compose").frame(Frame::new().fill(look::canvas()).inner_margin(Margin::symmetric(16, 12))).show(ui, |ui| {
            self.media.staged_ui(ui);
            let mut go = false;
            ui.horizontal(|ui| {
                if self.media.recording() {
                    // Recording: a red dot and the word, the time, Cancel; the
                    // round button sends it.
                    Frame::new().fill(look::pane()).stroke(Stroke::new(1.0, look::line())).corner_radius(22.0).inner_margin(Margin::symmetric(16, 12)).show(ui, |ui| {
                        ui.set_width(ui.available_width() - 64.0);
                        ui.horizontal(|ui| {
                            let (r, _) = ui.allocate_exact_size(Vec2::splat(12.0), Sense::hover());
                            ui.painter().circle_filled(r.center(), 6.0, look::bad());
                            ui.label(RichText::new(format!("Recording  {}", self.media.recorded(now))).size(15.5).strong().color(look::text()));
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if look::quiet(ui, "Cancel") {
                                    self.media.stop(false);
                                }
                            });
                        });
                    });
                    let b = crate::ui::kit::icons::button(ui, crate::ui::kit::icons::Icon::Send, 44.0, look::accent(), look::on_accent(), true);
                    if b.on_hover_text("Stop and send").clicked() {
                        self.media.stop(true);
                    }
                    return;
                }
                let attach = crate::ui::kit::icons::button(ui, crate::ui::kit::icons::Icon::Plus, 40.0, look::pane(), look::accent(), true);
                if attach.on_hover_text("Send photos, audio, video or documents (or drop them here, or paste a picture)").clicked() {
                    self.media.pick(ui.ctx());
                }
                let ready = !self.draft.trim().is_empty() || !self.media.staged.is_empty();
                Frame::new().fill(look::pane()).stroke(Stroke::new(1.0, look::line())).corner_radius(22.0).inner_margin(Margin::symmetric(16, 10)).show(ui, |ui| {
                    let edit = ui.add(
                        egui::TextEdit::multiline(&mut self.draft)
                            .hint_text(if self.media.staged.is_empty() { "Message" } else { "Add a caption" })
                            .frame(Frame::NONE)
                            .margin(0.0)
                            .desired_rows(1)
                            .desired_width(ui.available_width() - 64.0)
                            .font(FontId::proportional(15.5)),
                    );
                    if edit.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter) && !i.modifiers.shift) {
                        go = true;
                    }
                });
                if !ready && super::media::Media::can_record() {
                    let b = crate::ui::kit::icons::button(ui, crate::ui::kit::icons::Icon::Mic, 44.0, look::accent(), look::on_accent(), true);
                    if b.on_hover_text("Record a voice message").clicked() {
                        self.media.record(now);
                    }
                } else {
                    go |= send_button(ui, ready);
                }
            });
            if go {
                let text = std::mem::take(&mut self.draft);
                let text = text.trim_end_matches('\n').to_owned();
                if !self.media.staged.is_empty() {
                    self.media.send_staged(&s.net, &chat, text);
                } else if !text.trim().is_empty() {
                    s.net.act(&Query::Send { chat: chat.clone(), body: text }, |_| ());
                }
            }
        });
        if !s.chat.is_empty() && ui.ctx().input(|i| !i.raw.hovered_files.is_empty()) {
            drop_hint(ui);
        }
        let msgs = s.thread();
        wallpaper(ui);
        egui::ScrollArea::vertical().auto_shrink(false).stick_to_bottom(true).show(ui, |ui| {
            ui.add_space(28.0);
            let title = group.map_or(s.chat.clone(), |g| g.name.clone());
            let about = match (group, person) {
                (Some(g), _) => format!("Group · {} member{}", g.members.len(), if g.members.len() == 1 { "" } else { "s" }),
                (None, Some(p)) if p.live => "On ndexr · online now".to_owned(),
                (None, Some(p)) if !p.seen.is_empty() => format!("On ndexr · {}", seen_line(&p.seen, &inbox.now, off)),
                _ => "On ndexr".to_owned(),
            };
            let detail = match (group, person) {
                (Some(g), _) => g.members.join(", "),
                (None, Some(p)) => p.email.clone(),
                _ => String::new(),
            };
            intro(ui, &title, &about, &detail, person.is_some_and(|p| p.live), group.is_some());
            if msgs.is_empty() {
                ui.add_space(8.0);
                day_chip(ui, "No messages yet · say hello");
            }
            let mut last_day = String::new();
            for (i, m) in msgs.iter().enumerate() {
                let day = look::day_at(&m.at, &inbox.now, off);
                let new_day = day != last_day;
                if new_day {
                    ui.add_space(6.0);
                    day_chip(ui, &day);
                    ui.add_space(6.0);
                    last_day = day;
                }
                let first = new_day || i == 0 || msgs[i - 1].who != m.who;
                let next_same = msgs.get(i + 1).is_some_and(|n| n.who == m.who && look::day_at(&n.at, &inbox.now, off) == last_day);
                let group = gid.is_some();
                let lk = Look { name: group && first && !m.mine, face: group && !m.mine && !next_same, group, ticks: !group, tail: first };
                if m.kind == "file" {
                    self.media.bubble(ui, &s.net, m, lk, off);
                } else {
                    bubble(ui, m, lk, off);
                }
                ui.add_space(if next_same { 2.0 } else { 10.0 });
            }
            ui.add_space(8.0);
        });
    }
}

fn count(label: &str, n: usize) -> String {
    if n > 0 {
        format!("{label} {n}")
    } else {
        label.to_owned()
    }
}

fn section(ui: &mut egui::Ui, title: &str) {
    Frame::new().inner_margin(Margin { left: 18, right: 0, top: 14, bottom: 6 }).show(ui, |ui| {
        ui.label(RichText::new(title).size(13.0).color(look::accent()));
    });
}

/// One conversation in the list; true when clicked.
#[allow(clippy::too_many_arguments)]
fn row(ui: &mut egui::Ui, open: bool, title: &str, preview: &str, when: &str, live: bool, unread: i64, group: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(egui::vec2(ui.available_width(), ROW_H), Sense::click());
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    if open {
        ui.painter().rect_filled(rect, 0.0, look::picked());
    } else if r.hovered() {
        ui.painter().rect_filled(rect, 0.0, look::hover());
    }
    let p = ui.painter();
    look::paint_avatar(ui, Pos2::new(rect.left() + 18.0 + 24.0, rect.center().y), 48.0, title, live, group);
    let x = rect.left() + 18.0 + 48.0 + 14.0;
    let right = rect.right() - 16.0;
    let when_g = p.layout_no_wrap(when.to_owned(), FontId::proportional(12.0), if unread > 0 { look::accent() } else { look::muted() });
    p.galley(Pos2::new(right - when_g.size().x, rect.top() + 17.0), when_g.clone(), look::text());
    let name_w = right - x - when_g.size().x - 10.0;
    let name = p.layout_job(look::one_line(title, 16.0, look::text(), name_w));
    p.galley(Pos2::new(x, rect.top() + 14.0), name, look::text());
    let badge_w = if unread > 0 { 30.0 } else { 0.0 };
    let prev = p.layout_job(look::one_line(preview, 14.0, if unread > 0 { look::text() } else { look::muted() }, right - x - badge_w));
    p.galley(Pos2::new(x, rect.top() + 40.0), prev, look::text());
    if unread > 0 {
        look::paint_badge(ui, Pos2::new(right - 10.0, rect.top() + 49.0), unread, look::live());
    }
    p.hline(x..=rect.right(), rect.bottom() - 0.5, Stroke::new(1.0, look::line()));
    r.clicked()
}

fn invitation(ui: &mut egui::Ui, s: &mut Shared, id: i64, name: &str) {
    Frame::new().fill(look::accent_soft()).inner_margin(Margin::symmetric(18, 12)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal(|ui| {
            look::avatar(ui, name, 40.0, false);
            ui.vertical(|ui| {
                ui.label(RichText::new(name).strong().color(look::text()));
                ui.label(RichText::new("invited you to this group").size(13.0).color(look::muted()));
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if look::quiet(ui, "Decline") {
                    s.net.act(&Query::GroupJoin { id, accept: false }, |_| ());
                }
                if look::primary(ui, "Join") {
                    s.net.act(&Query::GroupJoin { id, accept: true }, |_| ());
                }
            });
        });
    });
}

/// A small centred label on the canvas: the day, or "no messages yet".
pub(crate) fn day_chip(ui: &mut egui::Ui, text: &str) {
    let g = ui.painter().layout_no_wrap(text.to_owned(), FontId::proportional(12.5), look::muted());
    let (row, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), g.size().y + 10.0), Sense::hover());
    let r = Rect::from_center_size(row.center(), g.size() + egui::vec2(24.0, 10.0));
    ui.painter().rect_filled(r, 8.0, look::pane());
    ui.painter().galley(r.min + egui::vec2(12.0, 5.0), g, look::muted());
}

/// A drawn chevron back to the list (the font has no arrow); true when clicked.
pub(crate) fn back_button(ui: &mut egui::Ui) -> bool {
    let (rect, r) = ui.allocate_exact_size(Vec2::new(28.0, 42.0), Sense::click());
    let c = rect.center();
    let colour = if r.hovered() { look::accent() } else { look::text() };
    ui.painter().line(vec![c + egui::vec2(4.0, -8.0), c + egui::vec2(-4.0, 0.0), c + egui::vec2(4.0, 8.0)], Stroke::new(2.2, colour));
    r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked()
}

/// A round send button with a drawn arrow; true when clicked.
pub(crate) fn send_button(ui: &mut egui::Ui, ready: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::click());
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text("Send (Enter)");
    let c = rect.center();
    ui.painter().circle_filled(c, 22.0, if ready { look::accent() } else { look::line() });
    let pts = vec![c + egui::vec2(-7.0, -8.0), c + egui::vec2(9.0, 0.0), c + egui::vec2(-7.0, 8.0), c + egui::vec2(-4.0, 0.0)];
    ui.painter().add(egui::Shape::convex_polygon(pts, if ready { look::on_accent() } else { look::muted() }, Stroke::NONE));
    r.clicked()
}

/// What a bubble carries besides its message.
#[derive(Clone, Copy)]
pub(crate) struct Look {
    /// The sender's name on top (groups, first of a run).
    pub name: bool,
    /// The sender's face beside it (groups, last of a run).
    pub face: bool,
    /// In a group: leave room on the left for faces.
    pub group: bool,
    /// Read marks on mine (person to person, where read means something).
    pub ticks: bool,
    /// First of a run: the corner toward the sender is squared, as a tail.
    pub tail: bool,
}

/// One message as a bubble: mine on the right in the accent colour, theirs on
/// the left in white.
pub(crate) fn bubble(ui: &mut egui::Ui, m: &Message, look_: Look, off: i64) {
    let full = ui.available_width();
    let max = (full * 0.68).min(560.0);
    let pad = Vec2::new(12.0, 8.0);
    let (fg, bg, meta) = if m.mine { (look::on_accent(), look::accent(), look::on_accent().gamma_multiply(0.75)) } else { (look::text(), look::bubble(), look::muted()) };
    let text = match m.kind.as_str() {
        "site" => format!("Site: {}", m.body),
        "file" => format!("File: {} · open it in Cove", m.body),
        _ => m.body.clone(),
    };
    let p = ui.painter();
    let body = p.layout(text, FontId::proportional(15.0), fg, max - 2.0 * pad.x);
    let who = look_.name.then(|| p.layout_no_wrap(m.who.clone(), FontId::proportional(13.0), look::tint(&m.who)));
    let time = p.layout_no_wrap(look::clock_at(&m.at, off), FontId::proportional(11.0), meta);
    let ticks = m.mine && look_.ticks;
    let stamp_w = time.size().x + if ticks { 20.0 } else { 0.0 };
    let name_h = who.as_ref().map_or(0.0, |g| g.size().y + 2.0);
    // The time sits on the last line when it fits, else on a line of its own.
    let last_w = body.rows.last().map_or(0.0, |r| r.rect().width());
    let inline = last_w + 10.0 + stamp_w <= max - 2.0 * pad.x;
    let inner_w = body.size().x.max(who.as_ref().map_or(0.0, |g| g.size().x)).max(if inline { last_w + 10.0 + stamp_w } else { stamp_w });
    let inner_h = name_h + body.size().y + if inline { 0.0 } else { time.size().y + 2.0 };
    let size = Vec2::new(inner_w, inner_h) + 2.0 * pad;
    let side = if look_.group { 56.0 } else { 18.0 };
    let (row, resp) = ui.allocate_exact_size(egui::vec2(full, size.y), Sense::click());
    let left = if m.mine { row.right() - 18.0 - size.x } else { row.left() + side };
    let rect = Rect::from_min_size(Pos2::new(left, row.top()), size);
    if look_.face {
        look::paint_avatar(ui, Pos2::new(row.left() + 18.0 + 15.0, rect.bottom() - 15.0), 30.0, &m.who, false, false);
    }
    let p = ui.painter();
    // A faint shadow under the white ones, so they lift off the canvas.
    let corners = match (look_.tail, m.mine) {
        (true, true) => egui::CornerRadius { nw: 14, ne: 4, sw: 14, se: 14 },
        (true, false) => egui::CornerRadius { nw: 4, ne: 14, sw: 14, se: 14 },
        _ => egui::CornerRadius::same(14),
    };
    if !m.mine {
        p.rect_filled(rect.translate(egui::vec2(0.0, 1.0)), corners, Color32::from_black_alpha(14));
    }
    p.rect_filled(rect, corners, bg);
    let mut y = rect.top() + pad.y;
    if let Some(g) = who {
        p.galley(Pos2::new(rect.left() + pad.x, y), g, look::text());
        y += name_h;
    }
    let body_h = body.size().y;
    p.galley(Pos2::new(rect.left() + pad.x, y), body, fg);
    let ty = if inline { y + body_h - time.size().y } else { y + body_h + 2.0 };
    let tx = rect.right() - pad.x - stamp_w;
    let th = time.size().y;
    p.galley(Pos2::new(tx, ty), time, meta);
    if ticks {
        let colour = if m.read { look::on_accent() } else { meta };
        paint_ticks(p, Pos2::new(rect.right() - pad.x - 16.0, ty + th / 2.0), m.read, colour);
    }
    if m.kind == "site" && resp.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if m.kind == "site" && resp.clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(format!("https://{}/", m.body)));
    }
    resp.context_menu(|ui| {
        if ui.button("Copy text").clicked() {
            ui.ctx().copy_text(m.body.clone());
            ui.close();
        }
    });
}

/// One check for sent, two for read, drawn from `at` (left, middle height).
pub(crate) fn paint_ticks(p: &egui::Painter, at: Pos2, read: bool, colour: Color32) {
    let stroke = Stroke::new(1.4, colour);
    let check = |x: f32| [at + egui::vec2(x, 0.0), at + egui::vec2(x + 3.0, 3.0), at + egui::vec2(x + 9.0, -4.0)];
    p.line(check(0.0).to_vec(), stroke);
    if read {
        p.line(check(5.0)[1..].to_vec(), stroke);
    }
}

/// Over the conversation while a file is dragged over the window.
fn drop_hint(ui: &egui::Ui) {
    let r = ui.max_rect().shrink(12.0);
    let p = ui.ctx().layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("chat-drop")));
    p.rect_filled(r, 16.0, look::canvas().gamma_multiply(0.92));
    p.rect_stroke(r, 16.0, Stroke::new(2.0, look::accent()), egui::StrokeKind::Inside);
    p.text(r.center(), Align2::CENTER_CENTER, "Drop to send in this chat", FontId::proportional(20.0), look::text());
}

/// "last seen today at 1:10 AM", "last seen Sunday", or "on ndexr" when never.
fn seen_line(seen: &str, now: &str, off: i64) -> String {
    match look::day_at(seen, now, off).as_str() {
        "" => "on ndexr".to_owned(),
        "Today" => format!("last seen today at {}", look::clock_at(seen, off)),
        "Yesterday" => format!("last seen yesterday at {}", look::clock_at(seen, off)),
        d => format!("last seen {d}"),
    }
}

/// A faint dot grid behind the conversation, as WhatsApp's doodles are.
fn wallpaper(ui: &egui::Ui) {
    let r = ui.available_rect_before_wrap();
    let p = ui.painter_at(r);
    let c = look::line().gamma_multiply(0.55);
    const STEP: f32 = 22.0;
    let mut y = r.top() + STEP / 2.0;
    let mut odd = false;
    while y < r.bottom() {
        let mut x = r.left() + if odd { STEP } else { STEP / 2.0 };
        while x < r.right() {
            p.circle_filled(Pos2::new(x, y), 1.1, c);
            x += STEP;
        }
        y += STEP;
        odd = !odd;
    }
}

/// Who this conversation is with, at its top: a large face, the name, and a line about them.
fn intro(ui: &mut egui::Ui, title: &str, about: &str, detail: &str, live: bool, group: bool) {
    ui.vertical_centered(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(88.0), Sense::hover());
        look::paint_avatar(ui, rect.center(), 88.0, title, live, group);
        ui.add_space(10.0);
        ui.label(RichText::new(title).size(20.0).strong().color(look::text()));
        ui.label(RichText::new(about).size(13.5).color(look::muted()));
        if !detail.is_empty() {
            ui.add_space(2.0);
            ui.add(egui::Label::new(RichText::new(detail).size(12.5).color(look::muted())).wrap());
        }
    });
    ui.add_space(22.0);
}

/// What the conversation side shows before one is picked.
fn welcome(ui: &mut egui::Ui, s: &mut Shared, naming: &mut bool) {
    ui.vertical_centered(|ui| {
        ui.add_space((ui.available_height() / 2.0 - 170.0).max(30.0));
        look::card().inner_margin(Margin::same(32)).corner_radius(20.0).show(ui, |ui| {
            ui.set_width(380.0);
            ui.vertical_centered(|ui| {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(84.0), Sense::hover());
                ui.painter().circle_filled(rect.center(), 42.0, look::accent_soft());
                crate::ui::kit::icons::paint(ui.painter(), egui::Rect::from_center_size(rect.center(), egui::vec2(44.0, 44.0)), crate::ui::kit::icons::Glyph::Chat, look::accent());
                ui.add_space(12.0);
                ui.label(RichText::new("Messages").size(22.0).strong().color(look::text()));
                ui.add_space(4.0);
                ui.label(RichText::new("Talk with anyone signed in to ndexr: pick a conversation, find someone, or start a group.").size(14.5).color(look::text()));
                ui.add_space(16.0);
                ui.horizontal(|ui| {
                    ui.add_space(60.0);
                    if look::primary(ui, "Find people") {
                        s.go = Some(super::Tab::People);
                    }
                    if look::quiet(ui, "Start a group") {
                        *naming = true;
                    }
                });
            });
        });
    });
}

#[cfg(test)]
mod tests {
    use super::seen_line;

    #[test]
    fn last_seen_reads_like_a_person_wrote_it() {
        let now = "2026-12-02 09:00";
        assert_eq!(seen_line("2026-12-02 08:10", now, 0), "last seen today at 8:10 AM");
        assert_eq!(seen_line("2026-12-01 23:05", now, 0), "last seen yesterday at 11:05 PM");
        assert_eq!(seen_line("2026-11-29 12:00", now, 0), "last seen Sunday");
        assert_eq!(seen_line("", now, 0), "on ndexr");
    }
}

//! Referrals: what one site's agent handed to another (`ndexr refer`, the
//! domain_referrals table), for the sites the viewer holds. The target's
//! holders move one to accepted, done or declined, with a note on what was done.

use std::collections::HashMap;

use eframe::egui::{self, Color32, Frame, Margin, RichText};

use crate::api::messenger::{Query, Referral, STATUSES};
use super::{Shared, Slot};
use super::look;

pub struct Referrals {
    list: Slot<Vec<Referral>>,
    all: bool,
    /// Which statuses are listed: "" is everything, "waiting" is open and
    /// accepted (work not finished), or one status.
    show: &'static str,
    find: String,
    notes: HashMap<i64, String>,
    want: bool,
    /// The server's clock, from the last inbox: what Today is.
    now: String,
}

impl Default for Referrals {
    fn default() -> Self {
        Referrals { list: Default::default(), all: false, show: "waiting", find: String::new(), notes: HashMap::new(), want: true, now: String::new() }
    }
}

impl Referrals {
    /// Open referrals the viewer can act on, once the list has loaded.
    pub fn waiting(&self) -> i64 {
        match &*self.list.lock().unwrap() {
            Some(Ok(l)) => l.iter().filter(|r| r.mine && waiting(&r.status)).count() as i64,
            _ => 0,
        }
    }

    pub fn ui(&mut self, ui: &mut egui::Ui, s: &Shared) {
        let inbox = s.inbox().unwrap_or_default();
        let admin = inbox.admin;
        self.now = inbox.now;
        if self.want {
            self.want = false;
            s.net.load(&Query::Referrals { all: self.all }, &self.list);
        }
        let list = self.list.lock().unwrap().clone();
        let narrow = look::narrow(ui);
        let pad = if narrow { 10 } else { 24 };
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(pad, pad)).show(ui, |ui| {
                look::column(ui, 900.0, |ui| {
                    ui.label(RichText::new("Referrals").size(if narrow { 22.0 } else { 26.0 }).strong().color(look::text()));
                    ui.label(RichText::new("Work one site's agent handed to another with `ndexr refer`, for the sites you hold.").color(look::text()));
                    ui.add_space(12.0);
                    look::search(ui, &mut self.find, "Search by site or ask", true);
                    ui.add_space(8.0);
                    // Each filter says how many it holds. "Open" alone listed
                    // nothing: agents accept a referral as they take it up, so
                    // 95 sat at accepted and 1 at open (2026-12-16).
                    let loaded: &[Referral] = match &list {
                        Some(Ok(l)) => l,
                        _ => &[],
                    };
                    let count = |f: &str| loaded.iter().filter(|r| shows(f, &r.status)).count();
                    ui.horizontal_wrapped(|ui| {
                        for (f, word) in [("waiting", "Waiting"), ("open", "Open"), ("accepted", "Accepted"), ("done", "Done"), ("declined", "Declined"), ("", "All")] {
                            let n = count(f);
                            if (n > 0 || f == "waiting" || f.is_empty()) && look::chip(ui, self.show == f, &format!("{}{word} · {n}", if self.show == f { "✓ " } else { "" })) {
                                self.show = f;
                            }
                        }
                        if admin && look::chip(ui, self.all, "Every site · admin") {
                            self.all = !self.all;
                            self.want = true;
                        }
                        if look::chip(ui, false, "Reload") {
                            self.want = true;
                        }
                    });
                    ui.add_space(14.0);
                    let list = match &list {
                        None => {
                            ui.add(crate::ui::kit::spinner::Spinner::new());
                            return;
                        }
                        Some(Err(e)) => {
                            ui.colored_label(look::bad(), e);
                            return;
                        }
                        Some(Ok(l)) => l,
                    };
                    let needle = self.find.trim().to_lowercase();
                    let shown: Vec<&Referral> = list
                        .iter()
                        .filter(|r| shows(self.show, &r.status))
                        .filter(|r| needle.is_empty() || [&r.from_domain, &r.to_domain, &r.ask].iter().any(|f| f.to_lowercase().contains(&needle)))
                        .collect();
                    ui.label(RichText::new(format!("{} shown · the latest {} loaded, waiting ones first", shown.len(), list.len())).size(13.0).color(look::text()));
                    ui.add_space(6.0);
                    if shown.is_empty() {
                        look::card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(if self.show == "waiting" { "Nothing waiting on these sites." } else { "None here." }).color(look::text()));
                        });
                    }
                    for r in shown {
                        self.card(ui, s, r, narrow);
                        ui.add_space(10.0);
                    }
                });
            });
        });
    }

    fn card(&mut self, ui: &mut egui::Ui, s: &Shared, r: &Referral, narrow: bool) {
        let mut card = look::card();
        if narrow {
            card = card.inner_margin(Margin::same(12));
        }
        card.show(ui, |ui| {
            ui.set_width(ui.available_width());
            // Status first, then who to whom: on a phone the status pill
            // sat right of a long name and ran off the card (2026-12-16).
            ui.horizontal_wrapped(|ui| {
                let c = status_colour(&r.status);
                pill(ui, &r.status, c.gamma_multiply(0.15), c);
                if r.severity == "high" {
                    pill(ui, "high", look::bad().gamma_multiply(0.15), look::bad());
                }
                pill(ui, &r.from_domain, look::canvas(), look::text());
                ui.label(RichText::new("to").size(13.0).color(look::text()));
                pill(ui, &r.to_domain, look::accent_soft(), look::accent());
            });
            ui.add_space(6.0);
            ui.label(RichText::new(&r.ask).size(15.5).color(look::text()));
            ui.add_space(2.0);
            let off = look::offset_minutes();
            let when = format!("{} {}", look::day_at(&r.created_at, &self.now, off), look::clock_at(&r.created_at, off));
            ui.label(RichText::new(format!("#{} · {when} · {}", r.id, r.created_by)).size(12.5).color(look::text()));
            if !r.why.is_empty() || !r.evidence.is_empty() {
                egui::CollapsingHeader::new(RichText::new("Why, and the evidence").size(13.5).color(look::accent())).id_salt(("ref", r.id)).show(ui, |ui| {
                    if !r.why.is_empty() {
                        ui.label(RichText::new(&r.why).color(look::text()));
                    }
                    if !r.evidence.is_empty() {
                        ui.add_space(4.0);
                        Frame::new().fill(look::canvas()).corner_radius(8.0).inner_margin(Margin::same(10)).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new(&r.evidence).monospace().color(look::text()));
                        });
                    }
                });
            }
            if !r.resolution.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("Resolution: {}", r.resolution)).italics().color(look::text()));
            }
            if r.mine {
                ui.add_space(8.0);
                let note = self.notes.entry(r.id).or_default();
                ui.add(egui::TextEdit::singleline(note).hint_text("What was done (optional)").desired_width(if narrow { ui.available_width() } else { 300.0 }).min_size(egui::vec2(0.0, if narrow { 40.0 } else { 0.0 })));
                ui.add_space(6.0);
                // The next step is the one filled button: Accept while it is
                // open, Mark done once accepted. On a phone every button is a
                // 44 pt target sharing the row.
                let next = if r.status == "open" { "accepted" } else { "done" };
                let acts: Vec<&str> = STATUSES.iter().copied().filter(|st| *st != r.status).collect();
                let each = if narrow { ((ui.available_width() - 6.0 * (acts.len() as f32 - 1.0)) / acts.len() as f32).max(70.0) } else { 0.0 };
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for st in acts {
                        let label = match st {
                            "open" => "Reopen",
                            "accepted" => "Accept",
                            "done" => "Mark done",
                            _ => "Decline",
                        };
                        let primary = st == next;
                        let (fill, colour) = if primary { (look::accent(), look::on_accent()) } else { (look::canvas(), look::text()) };
                        let text = RichText::new(label).size(if narrow { 15.5 } else { 14.5 }).color(colour);
                        let text = if primary { text.strong() } else { text };
                        let clicked = ui.add(egui::Button::new(text).fill(fill).corner_radius(18.0).min_size(egui::vec2(each, if narrow { 44.0 } else { 0.0 }))).clicked();
                        if clicked {
                            let (list, net, all) = (self.list.clone(), s.net.clone(), self.all);
                            let q = Query::Resolve { id: r.id, status: st.to_owned(), resolution: note.clone() };
                            s.net.act(&q, move |d| {
                                if d.ok {
                                    net.load(&Query::Referrals { all }, &list);
                                }
                            });
                        }
                    }
                });
            }
        });
    }
}

/// Not finished: nobody has done or declined it.
fn waiting(status: &str) -> bool {
    matches!(status, "open" | "accepted")
}

/// Whether filter `f` lists a referral at `status`.
fn shows(f: &str, status: &str) -> bool {
    match f {
        "" => true,
        "waiting" => waiting(status),
        _ => status == f,
    }
}

fn pill(ui: &mut egui::Ui, text: &str, fill: Color32, colour: Color32) {
    Frame::new().fill(fill).corner_radius(12.0).inner_margin(Margin::symmetric(10, 3)).show(ui, |ui| {
        ui.label(RichText::new(text).size(13.0).color(colour));
    });
}

fn status_colour(s: &str) -> Color32 {
    match s {
        "open" => look::warn(),
        "accepted" => look::accent(),
        "done" => look::live(),
        _ => look::muted(),
    }
}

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
    open_only: bool,
    find: String,
    notes: HashMap<i64, String>,
    want: bool,
    /// The server's clock, from the last inbox: what Today is.
    now: String,
}

impl Default for Referrals {
    fn default() -> Self {
        Referrals { list: Default::default(), all: false, open_only: true, find: String::new(), notes: HashMap::new(), want: true, now: String::new() }
    }
}

impl Referrals {
    pub fn ui(&mut self, ui: &mut egui::Ui, s: &Shared) {
        let inbox = s.inbox().unwrap_or_default();
        let admin = inbox.admin;
        self.now = inbox.now;
        if self.want {
            self.want = false;
            s.net.load(&Query::Referrals { all: self.all }, &self.list);
        }
        let list = self.list.lock().unwrap().clone();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(24, 24)).show(ui, |ui| {
                look::column(ui, 900.0, |ui| {
                    ui.label(RichText::new("Referrals").size(26.0).strong().color(look::text()));
                    ui.label(RichText::new("Work one site's agent handed to another with `ndexr refer`, for the sites you hold.").color(look::muted()));
                    ui.add_space(12.0);
                    look::search(ui, &mut self.find, "Search by site or ask", true);
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if look::chip(ui, self.open_only, "Open") {
                            self.open_only = true;
                        }
                        if look::chip(ui, !self.open_only, "Every status") {
                            self.open_only = false;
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
                            ui.spinner();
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
                        .filter(|r| !self.open_only || r.status == "open")
                        .filter(|r| needle.is_empty() || [&r.from_domain, &r.to_domain, &r.ask].iter().any(|f| f.to_lowercase().contains(&needle)))
                        .collect();
                    ui.label(RichText::new(format!("{} shown of {}", shown.len(), list.len())).size(13.0).color(look::muted()));
                    ui.add_space(6.0);
                    if shown.is_empty() {
                        look::card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new("Nothing waiting here.").color(look::muted()));
                        });
                    }
                    for r in shown {
                        self.card(ui, s, r);
                        ui.add_space(10.0);
                    }
                });
            });
        });
    }

    fn card(&mut self, ui: &mut egui::Ui, s: &Shared, r: &Referral) {
        look::card().show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                pill(ui, &r.from_domain, look::canvas(), look::text());
                ui.label(RichText::new("to").size(13.0).color(look::muted()));
                pill(ui, &r.to_domain, look::accent_soft(), look::accent());
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let c = status_colour(&r.status);
                    pill(ui, &r.status, c.gamma_multiply(0.15), c);
                    if r.severity == "high" {
                        pill(ui, "high", look::bad().gamma_multiply(0.15), look::bad());
                    }
                });
            });
            ui.add_space(6.0);
            ui.label(RichText::new(&r.ask).size(15.5).color(look::text()));
            ui.add_space(2.0);
            let off = look::offset_minutes();
            let when = format!("{} {}", look::day_at(&r.created_at, &self.now, off), look::clock_at(&r.created_at, off));
            ui.label(RichText::new(format!("#{} · {when} · {}", r.id, r.created_by)).size(12.5).color(look::muted()));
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
                ui.horizontal_wrapped(|ui| {
                    let note = self.notes.entry(r.id).or_default();
                    ui.add(egui::TextEdit::singleline(note).hint_text("What was done").desired_width(300.0));
                    for st in STATUSES.iter().filter(|st| **st != r.status) {
                        let label = match *st {
                            "open" => "Reopen",
                            "accepted" => "Accept",
                            "done" => "Mark done",
                            _ => "Decline",
                        };
                        let clicked = if *st == "done" { look::primary(ui, label) } else { look::quiet(ui, label) };
                        if clicked {
                            let (list, net, all) = (self.list.clone(), s.net.clone(), self.all);
                            let q = Query::Resolve { id: r.id, status: (*st).to_owned(), resolution: note.clone() };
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

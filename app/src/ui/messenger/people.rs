//! People: who is signed in right now (here or in Cove), the people you have
//! talked with, and a search over every ndexr username. A click on anyone
//! opens a chat with them.

use eframe::egui::{self, Frame, Margin, RichText, Sense, Vec2};

use crate::api::messenger::{Person, Query};
use super::{Shared, Slot};
use super::look;

const TILE: Vec2 = Vec2::new(180.0, 176.0);

#[derive(Default)]
pub struct People {
    text: String,
    /// What `found` answers: None until the first ask, "" for everyone.
    asked: Option<String>,
    found: Slot<Vec<Person>>,
}

impl People {
    pub fn ui(&mut self, ui: &mut egui::Ui, s: &mut Shared) {
        // Everyone at first, then as they type, once per change.
        let text = self.text.trim().to_owned();
        if self.asked.as_deref() != Some(text.as_str()) {
            s.net.load(&Query::Find { text: text.clone() }, &self.found);
            self.asked = Some(text.clone());
        }
        let found = self.found.lock().unwrap().clone();
        let people = s.inbox().map(|i| i.people).unwrap_or_default();
        egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            Frame::new().inner_margin(Margin::symmetric(24, 24)).show(ui, |ui| {
                look::column(ui, 980.0, |ui| {
                    ui.label(RichText::new("People").size(26.0).strong().color(look::text()));
                    ui.label(RichText::new("Everyone with an ndexr account can be found by username.").color(look::muted()));
                    ui.add_space(12.0);
                    look::search(ui, &mut self.text, "Find someone by username", true);
                    ui.add_space(18.0);
                    if !text.is_empty() {
                        heading(ui, "Results", None);
                        match found.clone() {
                            Some(Ok(list)) if list.is_empty() => {
                                ui.label(RichText::new("No username matches.").color(look::muted()));
                            }
                            Some(Ok(list)) => tiles(ui, s, &list.iter().collect::<Vec<_>>()),
                            Some(Err(e)) => {
                                ui.colored_label(look::bad(), e);
                            }
                            None => {
                                ui.add(crate::ui::kit::spinner::Spinner::new());
                            }
                        }
                        ui.add_space(22.0);
                    }
                    let live: Vec<&Person> = people.iter().filter(|p| p.live).collect();
                    heading(ui, "Online now", Some(live.len()));
                    if live.is_empty() {
                        look::card().show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(RichText::new("No one else is signed in at the moment. They show here the minute they are, in Cove or here.").color(look::muted()));
                        });
                    } else {
                        tiles(ui, s, &live);
                    }
                    let rest: Vec<&Person> = people.iter().filter(|p| !p.live).collect();
                    if !rest.is_empty() {
                        ui.add_space(22.0);
                        heading(ui, "People you have talked with", None);
                        tiles(ui, s, &rest);
                    }
                    // Everyone else with a username, online or not.
                    if let (true, Some(Ok(all))) = (text.is_empty(), &found) {
                        let shown: Vec<&str> = people.iter().map(|p| p.username.as_str()).collect();
                        let others: Vec<&Person> = all.iter().filter(|p| !shown.contains(&p.username.as_str())).collect();
                        if !others.is_empty() {
                            ui.add_space(22.0);
                            heading(ui, "Everyone on ndexr", Some(others.len()));
                            tiles(ui, s, &others);
                        }
                    }
                });
            });
        });
    }
}

fn heading(ui: &mut egui::Ui, title: &str, n: Option<usize>) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).size(17.0).strong().color(look::text()));
        if let Some(n) = n {
            ui.label(RichText::new(n.to_string()).size(14.0).color(if n > 0 { look::live() } else { look::muted() }));
        }
    });
    ui.add_space(6.0);
}

/// People as cards in rows that wrap with the width.
fn tiles(ui: &mut egui::Ui, s: &mut Shared, list: &[&Person]) {
    let gap = 12.0;
    let per = (((ui.available_width() + gap) / (TILE.x + gap)).floor() as usize).max(1);
    for chunk in list.chunks(per) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for p in chunk {
                tile(ui, s, p);
            }
        });
        ui.add_space(gap);
    }
}

fn tile(ui: &mut egui::Ui, s: &mut Shared, p: &Person) {
    let (rect, r) = ui.allocate_exact_size(TILE, Sense::click());
    let r = r.on_hover_cursor(egui::CursorIcon::PointingHand);
    let painter = ui.painter();
    painter.rect_filled(rect.translate(egui::vec2(0.0, 1.0)), 14.0, egui::Color32::from_black_alpha(10));
    painter.rect_filled(rect, 14.0, if r.hovered() { look::hover() } else { look::pane() });
    look::paint_avatar(ui, rect.center_top() + egui::vec2(0.0, 48.0), 64.0, &p.username, p.live, false);
    let painter = ui.painter();
    let name = painter.layout_job(look::one_line(&p.username, 15.5, look::text(), TILE.x - 20.0));
    painter.galley(rect.center_top() + egui::vec2(-name.size().x / 2.0, 92.0), name, look::text());
    let sub = if p.admin {
        ("ndexr team".to_owned(), look::accent())
    } else if !p.email.is_empty() {
        (p.email.clone(), look::muted())
    } else if p.live {
        ("online".to_owned(), look::live())
    } else {
        (p.last_at.get(..10).map(|d| format!("last message {d}")).unwrap_or_default(), look::muted())
    };
    let sub = painter.layout_job(look::one_line(&sub.0, 12.5, sub.1, TILE.x - 20.0));
    painter.galley(rect.center_top() + egui::vec2(-sub.size().x / 2.0, 114.0), sub, look::muted());
    let b = egui::Rect::from_center_size(rect.center_bottom() - egui::vec2(0.0, 24.0), egui::vec2(110.0, 30.0));
    painter.rect_filled(b, 15.0, look::accent_soft());
    painter.text(b.center(), egui::Align2::CENTER_CENTER, "Message", egui::FontId::proportional(14.0), look::accent());
    if r.clicked() {
        s.open(&p.username);
    }
}

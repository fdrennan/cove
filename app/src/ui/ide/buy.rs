//! Buying a name of one's own from the Projects search (operator, 2026-12-12:
//! "if approved by admin, should be able to create top level domains like
//! ndexr.science ... orgs, coms, etc with price given ahead"). Typing a word
//! and its ending (ndexr.org) asks the registrar for its price and whether it
//! is free (host/registrar.rs); the row says both. Picking it opens one
//! question with the price, and "Ask an admin" files a request; an admin's
//! Approve in Messages buys it and sets it up as the person's site.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use super::Ide;
use crate::api::{self, DomainQuote, Query};
use crate::ui::kit::theme;

type Answer = Result<DomainQuote, String>;

#[derive(Default)]
pub(crate) struct Buy {
    quotes: Arc<Mutex<HashMap<String, Option<Answer>>>>,
    /// The name being asked about, and what came of sending it.
    ask: Option<DomainQuote>,
    sent: Arc<Mutex<Option<Result<i64, String>>>>,
    /// An admin's own name that ndexr holds: the request filed, then set up
    /// at once (host/registrar.rs `register`) - None until asked.
    made: Arc<Mutex<Option<Option<Result<String, String>>>>>,
}

/// What the Projects search shows for a name to buy.
pub(crate) enum Line {
    /// Free: the row to pick, its words.
    Offer(DomainQuote, String),
    /// Anything else: one line saying why not, or that it is being asked.
    Note(String),
}

fn usd(x: f64) -> String {
    format!("${x:.2}")
}

impl Ide {
    /// The line for `name` when it is one to buy; asks the registrar once.
    pub(super) fn buy_line(&mut self, ctx: &egui::Context, name: &str) -> Option<Line> {
        if !api::registrable(name) {
            return None;
        }
        let name = name.trim().trim_end_matches('.').to_ascii_lowercase();
        let known = self.buy.quotes.lock().unwrap().get(&name).cloned();
        let answer = match known {
            Some(a) => a,
            None => {
                self.buy.quotes.lock().unwrap().insert(name.clone(), None);
                let (slot, n) = (self.buy.quotes.clone(), name.clone());
                self.backend.query(Query::DomainQuote { name: name.clone() }, ctx, move |r: Answer| {
                    slot.lock().unwrap().insert(n, Some(r));
                });
                None
            }
        };
        let tld = name.rsplit('.').next().unwrap_or_default().to_owned();
        Some(match answer {
            None => Line::Note(format!("Checking whether {name} is free, and its price…")),
            Some(Err(e)) => Line::Note(format!("{name}: {e}")),
            Some(Ok(q)) => match q.state.as_str() {
                "available" => {
                    let words = format!("+ Buy {name} · {} the first year, {} a year after · an admin approves", usd(q.price), usd(q.renew));
                    Line::Offer(q, words)
                }
                // In ndexr's own registrar account: nothing to buy.
                "ours" => {
                    let words = format!("+ Create {name} · ndexr holds this name already, nothing to buy");
                    Line::Offer(q, words)
                }
                "unsold" => Line::Note(format!("{name}: .{tld} names are sold by neither of ndexr's registrars (Amazon Route 53, Porkbun) - try .org, .com, .io or .dev")),
                "taken" => Line::Note(format!("{name} is registered by someone already - try another name")),
                _ => Line::Note(format!("{} did not say whether {name} is free - try again in a minute", q.registrar)),
            },
        })
    }

    pub(super) fn buy_pick(&mut self, q: DomainQuote) {
        self.buy.ask = Some(q);
        *self.buy.sent.lock().unwrap() = None;
        *self.buy.made.lock().unwrap() = None;
    }

    /// The question before asking: the price, what happens, and the request.
    pub(crate) fn buy_dialog(&mut self, ctx: &egui::Context) {
        let Some(q) = self.buy.ask.clone() else { return };
        let sent = self.buy.sent.lock().unwrap().clone();
        let held = q.state == "ours";
        // Whether the asker is an admin comes with the starter policy.
        if held && !self.starter_policy_asked && self.starter_policy.lock().unwrap().is_none() {
            self.ask_starter_policy(ctx);
        }
        let admin = self.starter_policy.lock().unwrap().as_ref().is_some_and(|p| p.admin);
        // An admin creating a name ndexr holds: once the request is filed,
        // approve it here rather than in Messages.
        if let (true, true, Some(Ok(id))) = (held, admin, &sent) {
            let mut made = self.buy.made.lock().unwrap();
            if made.is_none() {
                *made = Some(None);
                let slot = self.buy.made.clone();
                self.backend.query(Query::DomainRegister { request: *id }, ctx, move |r: Result<String, String>| {
                    *slot.lock().unwrap() = Some(Some(r));
                });
            }
        }
        let made = self.buy.made.lock().unwrap().clone();
        let mut open = true;
        let (mut ask, mut close) = (false, false);
        let title = if held { format!("Create {}?", q.name) } else { format!("Buy {}?", q.name) };
        egui::Window::new(RichText::new(title).font(theme::display(16.0)))
            .id(egui::Id::new("projects-buy-domain"))
            // Foreground, so app.rs `floating` hides the App pane's site.
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
            .open(&mut open)
            .show(ctx, |ui| {
                if held {
                    ui.label(RichText::new("ndexr holds this name already: nothing to buy").size(18.0).strong().color(theme::text_strong()));
                } else {
                    ui.label(RichText::new(format!("{} the first year, then {} a year", usd(q.price), usd(q.renew))).size(18.0).strong().color(theme::text_strong()));
                    ui.label(RichText::new(format!("The registrar's price, from {}.", q.registrar)).color(theme::text()));
                }
                ui.add_space(8.0);
                let first = if held && admin { "1. You are an admin, so it goes ahead now.".to_owned() } else { "1. An admin approves it.".to_owned() };
                let second = if held { format!("2. {} is set up for you, with its DNS and HTTPS.", q.name) } else { format!("2. {} is registered for you, with its DNS and HTTPS.", q.name) };
                for line in [
                    first,
                    second,
                    format!("3. It is in your projects as {}, a site of your own.", q.name),
                ] {
                    ui.label(RichText::new(line).color(theme::text()));
                }
                ui.add_space(10.0);
                match (&sent, &made) {
                    (Some(Ok(_)), Some(None)) => {
                        ui.horizontal(|ui| {
                            ui.add(crate::ui::kit::spinner::Spinner::new().size(14.0).color(theme::primary()));
                            ui.label(RichText::new(format!("Setting up {} - the platform's provisioner takes over", q.name)).color(theme::text()));
                        });
                    }
                    (Some(Ok(_)), Some(Some(Ok(h)))) => {
                        ui.label(RichText::new(format!("✓ {h} is being set up. It is in your projects; DNS and HTTPS follow within the hour.")).strong().color(theme::text_strong()));
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    }
                    (Some(Ok(id)), Some(Some(Err(e)))) => {
                        ui.label(RichText::new(format!("✕ Not set up: {e}")).strong().color(theme::text_strong()));
                        ui.label(RichText::new(format!("Request #{id} stays open in Messages; approve it there to try again.")).color(theme::text()));
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    }
                    (Some(Ok(id)), _) => {
                        ui.label(RichText::new(format!("✓ Asked (request #{id}). The answer comes in Messages.")).strong().color(theme::text_strong()));
                        if ui.button("Close").clicked() {
                            close = true;
                        }
                    }
                    _ => {
                        if let Some(Err(e)) = &sent {
                            ui.label(RichText::new(format!("✕ Not sent: {e}")).color(theme::text_strong()));
                        }
                        ui.horizontal(|ui| {
                            let go = if held && admin { format!("Create {}", q.name) } else { "Ask an admin".to_owned() };
                            if ui.add(theme::primary_button(&go)).clicked() {
                                ask = true;
                            }
                            if ui.button("Cancel").clicked() {
                                close = true;
                            }
                        });
                    }
                }
            });
        if ask {
            let today = crate::ui::software::now_secs() / 86_400;
            let what = if held {
                format!("Please set up {} for me as my site. ndexr holds the name already, so there is nothing to buy.", q.name)
            } else {
                format!(
                "Please buy {} for me: {} the first year and {} a year after, from {} (quoted on day {today} since 1970).",
                q.name,
                usd(q.price),
                usd(q.renew),
                q.registrar
                )
            };
            let slot = self.buy.sent.clone();
            *slot.lock().unwrap() = Some(Err("sending…".into()));
            self.backend.query(Query::SendRequest { domain: q.name.clone(), what, trying: api::REGISTER_TRYING.into(), blocked: false, files: Vec::new() }, ctx, move |r: Result<i64, String>| {
                *slot.lock().unwrap() = Some(r);
            });
        }
        if !open || close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.buy.ask = None;
        }
    }
}

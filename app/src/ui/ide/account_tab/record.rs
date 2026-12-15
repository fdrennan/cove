//! Account › Your record: what the person did in Cove, by domain and by time
//! (host/ledger.rs keeps it; operator, 2026-12-15: "a place of record for all
//! of the UI actions that are taken"). The domains they worked in with their
//! counts first, then every action, newest first. A domain's row filters the
//! list to it; the span picks how far back.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use super::{empty, footer, section, table, Col, FLEX};
use crate::api::{LedgerEntry, LedgerView, Query};
use crate::backend::Backend;
use crate::ui::kit::theme;

/// How far back the record looks, in days, and its word.
const SPANS: [(u32, &str); 4] = [(7, "7 days"), (30, "30 days"), (90, "90 days"), (365, "a year")];

/// Rows of the action list shown before "Show more".
const PAGE: usize = 50;

pub struct RecordPane {
    got: Arc<Mutex<Option<Result<LedgerView, String>>>>,
    asked: Option<u32>,
    days: u32,
    /// The domain the list is cut to; "" is every one.
    domain: String,
    shown: usize,
}

impl Default for RecordPane {
    fn default() -> Self {
        RecordPane { got: Arc::default(), asked: None, days: 30, domain: String::new(), shown: PAGE }
    }
}

impl RecordPane {
    pub fn ask(&mut self, backend: &Backend, ctx: &egui::Context) {
        self.asked = Some(self.days);
        let slot = self.got.clone();
        backend.query(Query::Ledger { days: self.days, domain: String::new() }, ctx, move |r: Result<LedgerView, String>| *slot.lock().unwrap() = Some(r));
    }

    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend) {
        if self.asked != Some(self.days) {
            self.ask(backend, ctx);
        }
        let got = self.got.lock().unwrap().clone();
        let count = match &got {
            Some(Ok(v)) => format!("{} actions · {} domains", v.total, v.domains.iter().filter(|d| !d.domain.is_empty()).count()),
            _ => String::new(),
        };
        let mut span = None;
        // Copied out: the body's closure borrows self whole.
        let days = self.days;
        section(
            ui,
            "Your record",
            &count,
            |ui| {
                // Right to left: the longest span is drawn first.
                for (d, word) in SPANS.iter().rev() {
                    let on = days == *d;
                    // The picked span in bold with a tick, never by colour alone.
                    let text = if on { RichText::new(format!("✓ {word}")).strong().color(theme::text_strong()) } else { RichText::new(*word).color(theme::text()) };
                    if ui.add(egui::Button::new(text.size(12.5)).frame(false)).clicked() && !on {
                        span = Some(*d);
                    }
                }
            },
            |ui| match &got {
                None => empty(ui, "Reading your record"),
                Some(Err(e)) => empty(ui, e),
                Some(Ok(v)) if v.entries.is_empty() => empty(ui, "Nothing in this span. What you do in Cove - saving files, running code, agent turns, builds, deploys - is kept here."),
                Some(Ok(v)) => self.body(ui, v),
            },
        );
        if let Some(d) = span {
            self.days = d;
            self.shown = PAGE;
        }
    }

    fn body(&mut self, ui: &mut egui::Ui, v: &LedgerView) {
        let now = crate::ui::software::now_secs();
        let cols = [
            Col { title: "Domain", w: FLEX, from: 0.0, right: false },
            Col { title: "Actions", w: 70.0, from: 0.0, right: true },
            Col { title: "Agent turns", w: 90.0, from: 420.0, right: true },
            Col { title: "Last", w: 110.0, from: 300.0, right: true },
        ];
        let mut pick = None;
        table(ui, "ledger-domains", &cols, v.domains.len(), |ui, r, c| {
            let d = &v.domains[r];
            match c {
                0 => {
                    let on = self.domain == d.domain;
                    let name = if d.domain.is_empty() { "no domain" } else { d.domain.as_str() };
                    let text = RichText::new(if on { format!("▸ {name}") } else { name.to_owned() }).size(13.0).color(theme::text_strong());
                    let text = if on { text.strong() } else { text };
                    if ui.add(egui::Button::new(text).frame(false).truncate()).on_hover_text(if on { "show every domain" } else { "show only this domain" }).clicked() {
                        pick = Some(if on { String::new() } else { d.domain.clone() });
                    }
                }
                1 => {
                    ui.label(RichText::new(d.actions.to_string()).size(13.0).color(theme::text()));
                }
                2 => {
                    ui.label(RichText::new(d.threads.to_string()).size(13.0).color(theme::text()));
                }
                _ => {
                    ui.label(RichText::new(ago(now, d.last)).size(12.5).color(theme::text()));
                }
            }
        });
        if let Some(p) = pick {
            self.domain = p;
            self.shown = PAGE;
        }

        let list: Vec<&LedgerEntry> = v.entries.iter().filter(|e| self.domain.is_empty() || e.domain == self.domain).collect();
        let n = list.len().min(self.shown);
        let cols = [
            Col { title: "When (UTC)", w: 120.0, from: 0.0, right: false },
            Col { title: "Domain", w: 170.0, from: 640.0, right: false },
            Col { title: "Action", w: 140.0, from: 0.0, right: false },
            Col { title: "Details", w: FLEX, from: 460.0, right: false },
        ];
        table(ui, "ledger-entries", &cols, n, |ui, r, c| {
            let e = list[r];
            let (words, strong) = match c {
                0 => (when(e.at), false),
                1 => (e.domain.clone(), false),
                2 => (act_words(&e.act), true),
                _ => (e.what.clone(), false),
            };
            let t = RichText::new(words).size(if c == 2 { 13.0 } else { 12.5 }).color(if strong { theme::text_strong() } else { theme::text() });
            ui.add(egui::Label::new(t).truncate()).on_hover_text(&e.what);
        });
        let mut more = false;
        footer(ui, |ui| {
            let of = if self.domain.is_empty() { String::new() } else { format!(" in {}", self.domain) };
            ui.label(RichText::new(format!("{n} of {}{of}", list.len())).size(12.5).color(theme::text()));
            if list.len() > n {
                more = ui.add(egui::Button::new(RichText::new("Show more").size(12.5).color(theme::text_strong())).frame(false)).clicked();
            }
        });
        if more {
            self.shown += PAGE * 4;
        }
    }
}

/// A query's name as words: "agent_run" -> "Agent run".
fn act_words(act: &str) -> String {
    let w = act.replace('_', " ");
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// "Dec 15 21:04" (UTC).
fn when(at: u64) -> String {
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (_, m, d) = crate::api::civil((at / 86_400) as i64);
    let s = at % 86_400;
    format!("{} {d} {:02}:{:02}", MONTHS[(m as usize - 1).min(11)], s / 3600, s % 3600 / 60)
}

fn ago(now: i64, at: u64) -> String {
    format!("{} ago", crate::ui::app::age_words(now - at as i64))
}

#[cfg(test)]
mod tests {
    #[test]
    fn times_and_names_read_as_words() {
        // 2026-12-15 21:04 UTC.
        assert_eq!(super::when(1_797_368_640), "Dec 15 21:04");
        assert_eq!(super::act_words("agent_run"), "Agent run");
    }
}

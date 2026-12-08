//! The editor's Format and Check (host/toolchain.rs): the file's own
//! formatter from the stack (styler for R, Black for Python, rustfmt, VS
//! Code's HTML/CSS/JSON services ...) and its diagnose tool (lintr, mypy,
//! clippy, tsc ...), with what Check finds in a Problems strip under the bar.
//! The same tools `cove tools` gives the agents, so the person and the agent
//! see the same problems.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use crate::api::{Query, ToolRun};
use crate::backend::Backend;
use crate::ui::kit::theme;

#[derive(Default)]
pub struct ToolPane {
    /// A format on its way back: the file, the text sent, and the answer.
    formatted: Arc<Mutex<Option<(String, String, Result<ToolRun, String>)>>>,
    /// The last Check: the file it was for, and the answer (None while it runs).
    checked: Arc<Mutex<Option<(String, Option<Result<ToolRun, String>>)>>>,
    pub busy_formatting: bool,
}

impl ToolPane {
    pub fn format(&mut self, backend: &Backend, ctx: &egui::Context, path: &str, text: &str) {
        self.busy_formatting = true;
        let slot = self.formatted.clone();
        let (p, t) = (path.to_owned(), text.to_owned());
        backend.query(Query::FormatCode { path: p.clone(), text: t.clone() }, ctx, move |r: Result<ToolRun, String>| {
            *slot.lock().unwrap() = Some((p, t, r));
        });
    }

    /// A finished format: (file, text it was given, formatted text) when it
    /// changed something, or the reason it could not, for the error line.
    pub fn take_format(&mut self) -> Option<Result<(String, String, String), String>> {
        let (path, sent, r) = self.formatted.lock().unwrap().take()?;
        self.busy_formatting = false;
        Some(match r {
            Ok(t) if t.ok => match t.text {
                Some(new) if new != sent => Ok((path, sent, new)),
                _ => Err(format!("already formatted ({})", t.tool)),
            },
            Ok(t) => Err(t.missing.map(|m| format!("no formatter: {m}")).unwrap_or_else(|| format!("{} could not format it: {}", t.tool, t.output.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("")))),
            Err(e) => Err(format!("not formatted: {e}")),
        })
    }

    pub fn check(&mut self, backend: &Backend, ctx: &egui::Context, path: &str) {
        *self.checked.lock().unwrap() = Some((path.to_owned(), None));
        let slot = self.checked.clone();
        let p = path.to_owned();
        backend.query(Query::Diagnose { path: p.clone() }, ctx, move |r: Result<ToolRun, String>| {
            *slot.lock().unwrap() = Some((p, Some(r)));
        });
    }

    pub fn checking(&self, path: &str) -> bool {
        matches!(&*self.checked.lock().unwrap(), Some((p, None)) if p == path)
    }

    /// The Problems strip for `path`, when a Check ran on it. Returns the line
    /// a row was clicked on.
    pub fn draw(&mut self, ui: &mut egui::Ui, path: &str) -> Option<usize> {
        let shown = self.checked.lock().unwrap().as_ref().filter(|(p, _)| p == path).map(|(_, r)| r.clone());
        let r = shown?;
        let (mut close, mut go) = (false, None);
        let head = match &r {
            None => "Checking…".to_owned(),
            Some(Err(e)) => format!("Check failed: {e}"),
            Some(Ok(t)) if t.missing.is_some() => format!("No checker: {}", t.missing.as_deref().unwrap_or("")),
            Some(Ok(t)) if t.diagnostics.is_empty() && t.ok => format!("No problems · {} · {:.1} s", t.tool, t.seconds),
            Some(Ok(t)) if t.diagnostics.is_empty() => format!("{} did not finish: {}", t.tool, t.output.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("")),
            Some(Ok(t)) => {
                let errors = t.diagnostics.iter().filter(|d| d.severity == "error").count();
                format!("{} problem{} · {errors} error{} · {} · {:.1} s", t.diagnostics.len(), if t.diagnostics.len() == 1 { "" } else { "s" }, if errors == 1 { "" } else { "s" }, t.tool, t.seconds)
            }
        };
        theme::strip(ui, theme::TOOL_H, theme::pane_hdr(), |ui| {
            ui.add_space(6.0);
            ui.label(RichText::new(head).size(11.5).strong());
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                close = theme::tool(ui, "Close", "hide the problems").clicked();
            });
        });
        if let Some(Ok(t)) = &r {
            if !t.diagnostics.is_empty() {
                egui::ScrollArea::vertical().id_salt("problems").max_height(140.0).show(ui, |ui| {
                    for d in &t.diagnostics {
                        // The severity is a word, never a colour alone (the
                        // operator is colour blind); errors are also bold.
                        let mut text = RichText::new(format!("{:>5}:{:<3} {:<7} {}{}", d.line, d.column, d.severity, d.message, if d.code.is_empty() { String::new() } else { format!("  [{}]", d.code) })).monospace().size(11.5);
                        if d.severity == "error" {
                            text = text.strong();
                        }
                        if ui.add(egui::Label::new(text).sense(egui::Sense::click()).truncate()).on_hover_text(format!("{}\n{}", d.message, d.source)).clicked() {
                            go = Some(d.line as usize);
                        }
                    }
                });
            }
        }
        if close {
            *self.checked.lock().unwrap() = None;
        }
        go
    }
}

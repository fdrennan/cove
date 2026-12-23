//! Rename a project from its tab's menu (operator, 2026-12-09: "rename a site
//! nasa.ndexr.io to roman.ndexr.io by right clicking on the domain tab, and
//! then having that rename actually across nginx and live"). The window asks
//! for the new name, starts Query::ProjectRename (assets/rename-project.sh,
//! run by `cove multiuser`) and follows its job; done, the tab takes the new
//! name and the project opens under it.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use super::Ide;
use crate::api::{JobView, Query};
use crate::ui::kit::theme;

type Slot = Arc<Mutex<Option<Result<JobView, String>>>>;

#[derive(Default)]
pub(crate) struct Renaming {
    from: String,
    /// What is typed: a whole name, or one word that takes the old name's
    /// place in front of the same zone ("roman" for nasa.ndexr.io).
    typed: String,
    job: Slot,
    started: bool,
    asked: f64,
    finished: bool,
}

impl Renaming {
    pub fn new(from: &str) -> Self {
        Renaming { from: from.to_owned(), typed: crate::ui::ide::tabs::Tabs::short(from).to_owned(), ..Default::default() }
    }
}

/// The new name `typed` asks for, beside `from`: a word becomes the first
/// label of `from`'s name, a name with a dot is taken whole.
pub fn new_name(from: &str, typed: &str) -> String {
    let t = typed.trim().trim_end_matches('/').trim_start_matches("https://").to_ascii_lowercase();
    if t.contains('.') {
        return t;
    }
    match from.split_once('.') {
        Some((_, zone)) if !t.is_empty() => format!("{t}.{zone}"),
        _ => t,
    }
}

impl Ide {
    pub(crate) fn start_rename(&mut self, host: &str) {
        self.renaming = Some(Renaming::new(host));
    }

    /// The rename window, while one is asked for. Drawn every frame by the app.
    pub fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut r) = self.renaming.take() else { return };
        let now = ctx.input(|i| i.time);
        let to = new_name(&r.from, &r.typed);
        let job = r.job.lock().unwrap().clone();
        // Follow the job every 1.5 s while it runs.
        if r.started && matches!(&job, Some(Ok(v)) if v.running) && now - r.asked > 1.5 {
            r.asked = now;
            let slot = r.job.clone();
            self.backend.query(Query::ProjectRenameJob, ctx, move |x: Result<JobView, String>| {
                if let Ok(v) = x {
                    *slot.lock().unwrap() = Some(Ok(v));
                }
            });
        }
        if r.started {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        // Done and worked: the tab, the project in front and the list follow.
        if !r.finished && matches!(&job, Some(Ok(v)) if !v.running && v.ok == Some(true)) {
            r.finished = true;
            self.tabs.rename(&r.from, &to);
            if self.domain.as_ref().is_some_and(|d| d.host == r.from) {
                self.pending_open = Some((to.clone(), now, 0.0));
            }
            self.refresh_domains(ctx);
        }
        let mut open = true;
        let mut close = false;
        egui::Window::new(format!("Rename {}", r.from)).id(egui::Id::new("project-rename")).open(&mut open).collapsible(false).resizable(false).default_width(520.0).show(ctx, |ui| {
            if !r.started {
                ui.label(RichText::new("New name").size(13.5).strong().color(theme::text_strong()));
                let e = ui.add(egui::TextEdit::singleline(&mut r.typed).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                if ui.memory(|m| m.focused().is_none()) {
                    e.request_focus();
                }
                let valid = to.contains('.') && to.ends_with(".ndexr.io") && to != r.from && crate::api::posit_mark(&to).is_none() && to.split('.').all(|l| !l.is_empty() && l.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-'));
                ui.add_space(6.0);
                ui.label(RichText::new(format!("https://{to}/")).monospace().size(13.5).strong().color(theme::text_strong()));
                ui.add_space(4.0);
                for line in [
                    "The folder, the registry and the web address all take the new name.".to_owned(),
                    format!("https://{}/ keeps working: it sends visitors to the new name.", r.from),
                ] {
                    ui.label(RichText::new(line).size(13.0).color(theme::text()));
                }
                if !valid && !r.typed.trim().is_empty() {
                    ui.label(RichText::new("✕ a new name is letters, digits and dashes, under ndexr.io, and not the same name").size(13.0).strong().color(theme::text_strong()));
                }
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    let go = ui.add_enabled(valid, theme::primary_button("Rename")).clicked() || (valid && e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
                    if ui.button("Cancel").clicked() {
                        close = true;
                    }
                    if go {
                        r.started = true;
                        r.asked = now;
                        *r.job.lock().unwrap() = Some(Ok(JobView { what: format!("rename {} to {to}", r.from), running: true, ..Default::default() }));
                        let slot = r.job.clone();
                        self.backend.query(Query::ProjectRename { from: r.from.clone(), to: to.clone() }, ctx, move |x: Result<JobView, String>| {
                            *slot.lock().unwrap() = Some(x);
                        });
                    }
                });
                return;
            }
            // Its log, newest at the bottom; the state as a mark and a word.
            let (mark, word) = match &job {
                Some(Ok(v)) if v.running => ("…", format!("renaming to {to}")),
                Some(Ok(v)) if v.ok == Some(true) => ("✓", format!("https://{to}/ is live; https://{}/ sends visitors there", r.from)),
                Some(Ok(_)) => ("✕", "stopped - see the last line".to_owned()),
                Some(Err(e)) => ("✕", e.clone()),
                None => ("…", "starting".to_owned()),
            };
            ui.horizontal_wrapped(|ui| {
                if mark == "…" {
                    ui.add(crate::ui::kit::spinner::Spinner::new());
                } else {
                    ui.label(RichText::new(mark).size(15.0).strong().color(theme::text_strong()));
                }
                ui.label(RichText::new(word).size(13.5).strong().color(theme::text_strong()));
            });
            if let Some(Ok(v)) = &job {
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(260.0).stick_to_bottom(true).show(ui, |ui| {
                    for l in &v.lines {
                        ui.label(RichText::new(l).monospace().size(12.0).color(theme::text()));
                    }
                });
            }
            let done = !matches!(&job, Some(Ok(v)) if v.running);
            if done {
                ui.add_space(6.0);
                if ui.button("Close").clicked() {
                    close = true;
                }
            }
        });
        let running = matches!(&*r.job.lock().unwrap(), Some(Ok(v)) if v.running);
        // Closing while it runs leaves the job running on the server; the
        // window only stops following it.
        if open && !close {
            self.renaming = Some(r);
        } else if running {
            crate::ui::ide::Ide::fail(&self.errors, format!("renaming {} goes on in the background", r.from));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::new_name;

    #[test]
    fn a_word_takes_the_first_label() {
        assert_eq!(new_name("nasa.ndexr.io", "roman"), "roman.ndexr.io");
        assert_eq!(new_name("nasa.ndexr.io", " Roman "), "roman.ndexr.io");
        assert_eq!(new_name("x.drennanfreddy.ndexr.io", "y"), "y.drennanfreddy.ndexr.io");
        assert_eq!(new_name("nasa.ndexr.io", "roman.ndexr.io"), "roman.ndexr.io");
        assert_eq!(new_name("nasa.ndexr.io", "https://roman.ndexr.io/"), "roman.ndexr.io");
    }
}

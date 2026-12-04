//! The Jobs tab: run a project's script on the machine's Slurm cluster and
//! follow it (host/slurm.rs). A job runs as the person, in the project's
//! folder, with the project's stack loaded, the same environment its app
//! gets. Workbench sells this launcher in a paid tier; here it is part of
//! Cove (docs/posit-brief.md §4).

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use crate::api::{FileText, JobSpec, Query, Slurm, SlurmJob, Submitted};
use crate::backend::Backend;
use crate::ui::kit::theme::{self, State};

type Slot<T> = Arc<Mutex<Option<T>>>;

/// The languages a job can load, as (spec word, what the person reads).
const LANGS: [(&str, &str); 4] = [("r", "R"), ("python", "Python"), ("julia", "Julia"), ("shell", "Shell, no stack")];

#[derive(Default)]
pub struct JobsPane {
    /// The project it was read for, and what came back.
    data: Slot<(String, Result<Slurm, String>)>,
    asked: f64,
    form: JobSpec,
    /// The project the form was filled for: a new project fills it afresh.
    form_for: String,
    sent: Slot<Result<Submitted, String>>,
    sending: bool,
    /// The job whose output is shown, and its output.
    open: Option<String>,
    log: Slot<(String, Result<FileText, String>)>,
    log_asked: f64,
}

/// What a job's state means to the person, drawn as a mark and a word so it
/// never rests on colour alone.
pub fn job_state(j: &SlurmJob) -> (State, String) {
    let word = |s: &str| s.to_lowercase().replace('_', " ");
    match j.state.as_str() {
        "RUNNING" | "CONFIGURING" | "COMPLETING" => (State::Active, format!("running {}", j.elapsed)),
        "PENDING" if !j.reason.is_empty() => (State::Attention, format!("waiting: {}", reason_words(&j.reason))),
        "PENDING" => (State::Attention, "waiting".into()),
        "COMPLETED" => (State::Good, "done".into()),
        "CANCELLED" => (State::Idle, "cancelled".into()),
        "FAILED" => (State::Failed, match j.exit {
            Some(c) => format!("failed, exit {c}"),
            None => "failed".into(),
        }),
        "ENDED" => (State::Failed, "ended without an exit code".into()),
        s => (State::Failed, word(s)),
    }
}

/// Slurm's pending reasons, in words.
fn reason_words(r: &str) -> String {
    match r {
        "Resources" => "for free CPUs or memory".into(),
        "Priority" => "behind other jobs".into(),
        "PartitionDown" | "PartitionInactive" => "the partition is down".into(),
        "ReqNodeNotAvail" => "the nodes it needs are unavailable".into(),
        "QOSMaxCpuPerUserLimit" | "AssocMaxCpuPerUserLimit" => "your CPU limit is in use".into(),
        r => r.to_owned(),
    }
}

/// The command that runs a file, by its extension, from the project's folder.
pub fn command_for(rel: &str) -> Option<(&'static str, String)> {
    let q = if rel.chars().all(|c| c.is_ascii_alphanumeric() || "/._-+".contains(c)) { rel.to_owned() } else { format!("'{}'", rel.replace('\'', r"'\''")) };
    let ext = rel.rsplit('.').next()?.to_ascii_lowercase();
    Some(match ext.as_str() {
        "r" => ("r", format!("Rscript {q}")),
        "py" => ("python", format!("python3 {q}")),
        "jl" => ("julia", format!("julia {q}")),
        "sh" => ("shell", format!("bash {q}")),
        "qmd" | "rmd" => ("r", format!("quarto render {q}")),
        _ => return None,
    })
}

impl JobsPane {
    fn poll(&mut self, backend: &Backend, ctx: &egui::Context, path: &str) {
        let now = ctx.input(|i| i.time);
        let (fresh, busy) = match &*self.data.lock().unwrap() {
            Some((p, Ok(v))) if p == path => (true, v.jobs.iter().any(|j| matches!(job_state(j).0, State::Active | State::Attention))),
            Some((p, Err(_))) if p == path => (true, false),
            _ => (false, false),
        };
        let every = if busy { 2.0 } else { 6.0 };
        if fresh && now - self.asked < every {
            return;
        }
        self.asked = now;
        let (slot, key) = (self.data.clone(), path.to_owned());
        backend.query(Query::Slurm { path: path.to_owned() }, ctx, move |r: Result<Slurm, String>| *slot.lock().unwrap() = Some((key, r)));
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(every));
    }

    /// The tab. `path`: the open project; `file`: the editor's file, relative
    /// to it, offered as the job's command.
    pub fn ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, path: &str, file: Option<String>) {
        self.poll(backend, ctx, path);
        let got = self.data.lock().unwrap().clone().filter(|(p, _)| p == path).map(|(_, r)| r);
        let v = match got {
            None => {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| ui.spinner());
                return;
            }
            Some(Err(e)) => {
                theme::state_mark(ui, State::Failed, &format!("Could not ask Slurm: {e}"));
                return;
            }
            Some(Ok(v)) if !v.here => {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| {
                    ui.label(RichText::new("No Slurm cluster on this machine").strong().color(theme::text_strong()));
                    ui.label(RichText::new("Jobs run where Cove runs. Open this project in a Cove on a cluster's login node and they go to its partitions.").color(theme::text()));
                });
                return;
            }
            Some(Ok(v)) => v,
        };
        if self.form_for != path {
            self.form_for = path.to_owned();
            let p = v.partitions.iter().find(|p| p.default).or(v.partitions.first());
            self.form = JobSpec { partition: p.map(|p| p.name.clone()).unwrap_or_default(), cpus: 1, mem_gb: 2, minutes: 60, lang: "r".into(), ..Default::default() };
            if let Some((lang, cmd)) = file.as_deref().and_then(command_for) {
                (self.form.lang, self.form.command) = (lang.into(), cmd);
                self.form.name = file.as_deref().unwrap_or_default().rsplit('/').next().unwrap_or_default().to_owned();
            }
        }
        egui::ScrollArea::vertical().id_salt("jobs").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(6.0);
            self.form_ui(ui, ctx, backend, path, &v, file.as_deref());
            ui.add_space(10.0);
            self.list_ui(ui, ctx, backend, path, &v);
        });
    }

    fn form_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, path: &str, v: &Slurm, file: Option<&str>) {
        egui::Frame::new().fill(theme::surface()).stroke(egui::Stroke::new(1.0, theme::moss())).corner_radius(8).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("New job").size(14.0).strong().color(theme::text_strong()));
                if let Some((lang, cmd)) = file.and_then(command_for) {
                    if ui.button(format!("Run {}", file.unwrap_or_default().rsplit('/').next().unwrap_or_default())).on_hover_text(format!("the command becomes: {cmd}")).clicked() {
                        (self.form.lang, self.form.command) = (lang.into(), cmd);
                        self.form.name = file.unwrap_or_default().rsplit('/').next().unwrap_or_default().to_owned();
                    }
                }
            });
            ui.add(egui::TextEdit::multiline(&mut self.form.command).hint_text("Rscript fit.R   (runs in the project's folder)").font(egui::FontId::monospace(12.5)).desired_rows(2).desired_width(f32::INFINITY));
            ui.horizontal_wrapped(|ui| {
                ui.label("Language");
                egui::ComboBox::from_id_salt("job-lang").selected_text(LANGS.iter().find(|l| l.0 == self.form.lang).map_or("Shell, no stack", |l| l.1)).show_ui(ui, |ui| {
                    for (k, w) in LANGS {
                        ui.selectable_value(&mut self.form.lang, k.to_owned(), w);
                    }
                });
                ui.label("Partition");
                egui::ComboBox::from_id_salt("job-part").selected_text(self.form.partition.clone()).show_ui(ui, |ui| {
                    for p in &v.partitions {
                        ui.selectable_value(&mut self.form.partition, p.name.clone(), &p.name);
                    }
                });
                ui.label("CPUs");
                ui.add(egui::DragValue::new(&mut self.form.cpus).range(1..=256));
                ui.label("Memory");
                ui.add(egui::DragValue::new(&mut self.form.mem_gb).range(0..=2048).suffix(" GB"));
                ui.label("Time");
                ui.add(egui::DragValue::new(&mut self.form.minutes).range(0..=100_000).suffix(" min"));
                ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut self.form.name).hint_text("cove-job").desired_width(120.0));
            });
            if let Some(p) = v.partitions.iter().find(|p| p.name == self.form.partition) {
                let limit = if p.time_limit == "infinite" { "no time limit".to_owned() } else { format!("up to {}", p.time_limit) };
                let free = if p.up { format!("{} of {} nodes free", p.free_nodes, p.nodes) } else { "down".to_owned() };
                ui.label(RichText::new(format!("{}: {free} · nodes of {} CPUs and {} GB · {limit}", p.name, p.cpus, p.mem_mb / 1024)).size(12.0).color(theme::text()));
            }
            ui.horizontal(|ui| {
                let ready = !self.form.command.trim().is_empty() && !self.sending;
                if ui.add_enabled(ready, theme::primary_button("Submit")).clicked() {
                    self.sending = true;
                    let slot = self.sent.clone();
                    *slot.lock().unwrap() = None;
                    backend.query(Query::SlurmSubmit { path: path.to_owned(), spec: self.form.clone() }, ctx, move |r: Result<Submitted, String>| *slot.lock().unwrap() = Some(r));
                }
                if self.sending {
                    ui.spinner();
                }
                let sent = self.sent.lock().unwrap().clone();
                if let Some(r) = sent {
                    if self.sending {
                        self.sending = false;
                        self.asked = 0.0;
                        if let Ok(s) = &r {
                            self.open = Some(s.id.clone());
                        }
                    }
                    match r {
                        Ok(s) => {
                            theme::state_mark(ui, State::Good, &format!("Submitted as job {}", s.id));
                            if !s.note.is_empty() {
                                ui.label(RichText::new(format!("Slurm: {}", s.note)).color(theme::warn()));
                            }
                        }
                        Err(e) => {
                            theme::state_mark(ui, State::Failed, &e);
                        }
                    }
                }
            });
        });
    }

    fn list_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, path: &str, v: &Slurm) {
        if v.jobs.is_empty() {
            ui.label(RichText::new("No jobs from this project yet. Each one you submit is listed here with its output.").color(theme::text()));
            return;
        }
        ui.label(RichText::new("This project's jobs").size(14.0).strong().color(theme::text_strong()));
        let mut cancel = None;
        let mut again = None;
        for j in &v.jobs {
            let (st, words) = job_state(j);
            let on = self.open.as_deref() == Some(j.rec.id.as_str());
            ui.horizontal(|ui| {
                theme::state_mark(ui, st, &words);
                let name = if j.rec.spec.name.is_empty() { "cove-job" } else { j.rec.spec.name.as_str() };
                let r = ui.add(egui::Button::selectable(on, RichText::new(format!("{}  {}", j.rec.id, name)).monospace().size(12.0)));
                if r.on_hover_text(&j.rec.spec.command).clicked() {
                    self.open = if on { None } else { Some(j.rec.id.clone()) };
                    self.log_asked = 0.0;
                }
                ui.label(RichText::new(format!("{} CPU · {} · {}", j.rec.spec.cpus, if j.rec.spec.mem_gb > 0 { format!("{} GB", j.rec.spec.mem_gb) } else { "default memory".into() }, j.rec.spec.partition)).size(12.0).color(theme::text()));
                if matches!(st, State::Active | State::Attention) {
                    if ui.small_button("Cancel").clicked() {
                        cancel = Some(j.rec.id.clone());
                    }
                } else if ui.small_button("Run again").on_hover_text("put this job's command and size in the form").clicked() {
                    again = Some(j.rec.spec.clone());
                }
            });
            if on {
                self.log_ui(ui, ctx, backend, path, j);
            }
        }
        if let Some(id) = cancel {
            let slot = self.sent.clone();
            backend.query(Query::SlurmCancel { path: path.to_owned(), id }, ctx, move |r: Result<(), String>| {
                if let Err(e) = r {
                    *slot.lock().unwrap() = Some(Err(e));
                }
            });
            self.asked = 0.0;
        }
        if let Some(spec) = again {
            self.form = spec;
        }
    }

    fn log_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, path: &str, j: &SlurmJob) {
        let now = ctx.input(|i| i.time);
        let live = matches!(job_state(j).0, State::Active | State::Attention);
        let have = matches!(&*self.log.lock().unwrap(), Some((id, _)) if *id == j.rec.id);
        if !have || (live && now - self.log_asked > 1.5) || (!live && self.log_asked == 0.0) {
            self.log_asked = now;
            let (slot, id) = (self.log.clone(), j.rec.id.clone());
            backend.query(Query::SlurmLog { path: path.to_owned(), id: id.clone() }, ctx, move |r: Result<FileText, String>| *slot.lock().unwrap() = Some((id, r)));
            if live {
                ctx.request_repaint_after(std::time::Duration::from_millis(1500));
            }
        }
        let got = self.log.lock().unwrap().clone().filter(|(id, _)| *id == j.rec.id).map(|(_, r)| r);
        egui::Frame::new().fill(theme::bg()).stroke(egui::Stroke::new(1.0, theme::moss())).corner_radius(6).inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(RichText::new(&j.rec.spec.command).monospace().size(12.0).color(theme::text_strong()));
            match got {
                None => {
                    ui.spinner();
                }
                Some(Err(e)) => {
                    theme::state_mark(ui, State::Failed, &e);
                }
                Some(Ok(f)) if f.path.is_empty() => {
                    ui.label(RichText::new("No output yet. The job writes here once it starts.").color(theme::text()));
                }
                Some(Ok(f)) => {
                    theme::log_scroll(egui::ScrollArea::both().id_salt(("job-log", j.rec.id.as_str())).max_height(320.0).auto_shrink([false, true]).stick_to_bottom(true), ui, |ui| {
                        theme::selectable_job(ui, crate::ui::kit::ansi::job(&f.text, egui::FontId::monospace(11.5), theme::text()), false);
                    });
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_becomes_its_command_and_a_state_its_words() {
        assert_eq!(command_for("analysis/fit.R"), Some(("r", "Rscript analysis/fit.R".into())));
        assert_eq!(command_for("my run.py"), Some(("python", "python3 'my run.py'".into())));
        assert_eq!(command_for("server.js"), None);
        let job = |state: &str, reason: &str, exit| SlurmJob { state: state.into(), reason: reason.into(), exit, ..Default::default() };
        assert_eq!(job_state(&job("PENDING", "Resources", None)).1, "waiting: for free CPUs or memory");
        assert_eq!(job_state(&job("FAILED", "", Some(3))).1, "failed, exit 3");
        assert_eq!(job_state(&job("OUT_OF_MEMORY", "", None)), (State::Failed, "out of memory".into()));
    }
}

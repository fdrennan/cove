//! The Jobs tab: what a project runs by the clock (schedules.rs), and its
//! scripts on the machine's Slurm cluster, followed here (host/slurm.rs). A job runs as the person, in the project's
//! folder, with the project's stack loaded, the same environment its app
//! gets. Workbench sells this launcher in a paid tier; here it is part of
//! Cove (docs/posit-brief.md §4).

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use crate::api::{FileText, JobSpec, Modules, Query, Slurm, SlurmJob, Submitted};
use crate::backend::Backend;
use crate::ui::kit::modules::{extra_menu, join_modules, module_menu, split_modules};
use crate::ui::kit::theme::{self, State};

type Slot<T> = Arc<Mutex<Option<T>>>;

/// What a language's job ran in before modules were picked (host/slurm.rs
/// `default_modules`): how a record without modules reads into the form.
pub(super) fn lang_modules(lang: &str) -> &'static str {
    match lang {
        "r" | "python" => "env/r4.6_py3.13-release",
        "julia" => "Julia",
        _ => "",
    }
}

/// The program a command starts that a module has to give: R, Python or
/// Julia, by the first word of its first line. None: a shell command, a
/// script of its own, or a program the stack names some other way.
pub fn needs(command: &str) -> Option<&'static str> {
    let line = command.lines().map(str::trim).find(|l| !l.is_empty() && !l.starts_with('#'))?;
    let word = line.split_whitespace().next()?.rsplit('/').next()?;
    Some(match word {
        "Rscript" | "R" => "R",
        w if w == "python" || w.starts_with("python3") || w == "pip" || w == "pip3" => "Python",
        "julia" => "Julia",
        _ => return None,
    })
}

/// Whether `mods` gives `program`: Some(false) when none of them does, None
/// when a purpose set is among them and might (its name does not say).
pub fn gives(mods: &str, program: &str) -> Option<bool> {
    let mut unsure = false;
    for m in mods.split_whitespace().map(str::to_ascii_lowercase) {
        let combo = m.starts_with("env/") && m.contains("_py");
        let has = match program {
            "R" => combo || m.starts_with("env/r/") || m.starts_with("r/"),
            "Python" => combo || m.starts_with("env/python/") || m.starts_with("python/"),
            p => m.starts_with(&format!("{}/", p.to_ascii_lowercase())) || m == p.to_ascii_lowercase(),
        };
        if has {
            return Some(true);
        }
        unsure |= m.starts_with("env/") && !combo && !["env/r/", "env/python/", "env/rust/"].iter().any(|f| m.starts_with(f));
    }
    if unsure { None } else { Some(false) }
}

/// The modules that give `program`, changed as little as can be: the
/// project's environment when it gives it, else the stack's first set that
/// does, put in place of the environment (what is layered on it stays);
/// Julia is layered on.
pub fn with_program(mods: &str, program: &str, project: &str, stack: Option<&Modules>) -> Option<String> {
    let (base, extra) = split_modules(mods);
    if program == "Julia" {
        let j = stack.and_then(|m| m.other.iter().find(|n| n.starts_with("Julia/")).cloned()).unwrap_or_else(|| "Julia".into());
        let mut extra = extra;
        extra.push(j);
        return Some(join_modules(&base, &extra));
    }
    let project_base = split_modules(project).0;
    let env = if gives(&project_base, program) == Some(true) {
        project_base
    } else {
        let sets = stack.map(|m| m.env.clone()).unwrap_or_default();
        sets.iter().find(|n| n.contains("_py")).or_else(|| sets.iter().find(|n| gives(n, program) == Some(true))).cloned().unwrap_or_else(|| lang_modules("r").into())
    };
    (env != base).then(|| join_modules(&env, &extra))
}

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
    /// The stack's modules, for the picker; asked once.
    modules: Slot<Modules>,
    modules_asked: bool,
    filter: String,
    /// The view picked; until then the cluster's where there is one.
    cluster: Option<bool>,
    schedules: super::schedules::SchedulesPane,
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

/// What runs `file`: its name, command and modules, `mods` changed when they
/// lack its program.
pub(super) fn for_file(file: &str, mods: &str, env: &str, stack: &Option<Modules>) -> Option<(String, String, String)> {
    let (_, cmd) = command_for(file)?;
    let fixed = needs(&cmd).filter(|p| gives(mods, p) == Some(false)).and_then(|p| with_program(mods, p, env, stack.as_ref()));
    Some((file.rsplit('/').next().unwrap_or_default().to_owned(), cmd, fixed.unwrap_or_else(|| mods.to_owned())))
}

/// "Runs in": the environment and the modules layered on it, the
/// project's by default; under it, whether they give the command's
/// program, and the change that would.
pub(super) fn modules_row(ui: &mut egui::Ui, id: &str, picked: &mut String, command: &str, env: &str, stack: &Option<Modules>, filter: &mut String) {
    ui.horizontal_wrapped(|ui| {
        ui.label("Runs in");
        let w = (ui.available_width() - 260.0).clamp(160.0, 300.0);
        module_menu(ui, id, picked, stack, w);
        extra_menu(ui, picked, stack, filter);
        let project = env.trim();
        if !project.is_empty() && picked.trim() != project && ui.small_button("Project's").on_hover_text(format!("run in the project's own modules: {project}")).clicked() {
            *picked = project.to_owned();
        }
        if !picked.trim().is_empty() && ui.small_button("No modules").on_hover_text("run on the machine's own programs, nothing loaded").clicked() {
            picked.clear();
        }
    });
    let mods = picked.trim().to_owned();
    let program = needs(command);
    ui.horizontal_wrapped(|ui| match (program, program.map(|p| gives(&mods, p))) {
        (Some(p), Some(Some(false))) => {
            let first = command.split_whitespace().next().unwrap_or_default().to_owned();
            theme::state_mark(ui, State::Attention, &format!("{first} needs {p}, and {} gives none", if mods.is_empty() { "no module".to_owned() } else { "none of these".to_owned() }));
            if let Some(fixed) = with_program(&mods, p, env, stack.as_ref()) {
                if ui.button(format!("Use {fixed}")).on_hover_text(format!("it loads {fixed}")).clicked() {
                    *picked = fixed;
                }
            }
        }
        (Some(p), Some(Some(true))) => {
            theme::state_mark(ui, State::Good, &format!("{p} comes from {}", mods));
        }
        _ if mods.is_empty() => {
            ui.label(RichText::new("Nothing is loaded: the command runs on the machine's own programs.").size(12.5).color(theme::text()));
        }
        _ => {
            ui.label(RichText::new(format!("Loads {mods}, in that order.")).size(12.5).color(theme::text()));
        }
    });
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

    /// The tab. `path`: the open project; `env`: the modules it runs in
    /// (its .ndexr-env), a job's default; `file`: the editor's file,
    /// relative to it, offered as the job's command.
    pub fn ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, path: &str, env: &str, file: Option<String>) {
        self.poll(backend, ctx, path);
        if !self.modules_asked {
            self.modules_asked = true;
            let slot = self.modules.clone();
            backend.query(Query::Modules, ctx, move |r: Result<Modules, String>| *slot.lock().unwrap() = Some(r.unwrap_or_else(|e| Modules { source: e, ..Default::default() })));
        }
        let got = self.data.lock().unwrap().clone().filter(|(p, _)| p == path).map(|(_, r)| r);
        if got.is_none() && self.cluster.is_none() {
            ui.add_space(12.0);
            ui.vertical_centered(|ui| ui.add(crate::ui::kit::spinner::Spinner::new()));
            return;
        }
        let cluster = self.cluster.unwrap_or(matches!(&got, Some(Ok(v)) if v.here));
        ui.add_space(4.0);
        ui.horizontal(|ui| {
            for (name, on) in [("Schedules", false), ("Cluster", true)] {
                if theme::segment(ui, name, cluster == on, true, 13.0).clicked() {
                    self.cluster = Some(on);
                }
            }
        });
        if !cluster {
            let stack = self.modules.lock().unwrap().clone();
            self.schedules.ui(ui, ctx, backend, path, env, file.as_deref(), &stack);
            return;
        }
        let v = match got {
            None => {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| ui.add(crate::ui::kit::spinner::Spinner::new()));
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
            let mods = if env.trim().is_empty() { lang_modules("r").to_owned() } else { env.trim().to_owned() };
            self.form = JobSpec { partition: p.map(|p| p.name.clone()).unwrap_or_default(), cpus: 1, mem_gb: 2, minutes: 60, modules: mods, ..Default::default() };
            if let Some(f) = file.as_deref() {
                self.take_file(f, env);
            }
        }
        egui::ScrollArea::vertical().id_salt("jobs").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(6.0);
            self.form_ui(ui, ctx, backend, path, env, &v, file.as_deref());
            ui.add_space(10.0);
            self.list_ui(ui, ctx, backend, path, &v);
        });
    }

    /// Put `file`'s command in the form, and the modules it needs when the
    /// picked ones lack its program.
    fn take_file(&mut self, file: &str, env: &str) {
        let made = for_file(file, &self.form.modules, env, &self.modules.lock().unwrap());
        if let Some((name, command, modules)) = made {
            (self.form.name, self.form.command, self.form.modules) = (name, command, modules);
        }
    }

    fn form_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, path: &str, env: &str, v: &Slurm, file: Option<&str>) {
        egui::Frame::new().fill(theme::surface()).stroke(egui::Stroke::new(1.0, theme::moss())).corner_radius(8).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new("New job").size(14.0).strong().color(theme::text_strong()));
                if let Some((f, (_, cmd))) = file.and_then(|f| Some((f, command_for(f)?))) {
                    if ui.button(format!("Run {}", f.rsplit('/').next().unwrap_or_default())).on_hover_text(format!("the command becomes: {cmd}")).clicked() {
                        self.take_file(f, env);
                    }
                }
            });
            ui.add(egui::TextEdit::multiline(&mut self.form.command).hint_text("Rscript fit.R   (runs in the project's folder)").font(egui::FontId::monospace(12.5)).desired_rows(2).desired_width(f32::INFINITY));
            let stack = self.modules.lock().unwrap().clone();
            modules_row(ui, "job-modules", &mut self.form.modules, &self.form.command, env, &stack, &mut self.filter);
            ui.horizontal_wrapped(|ui| {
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
                // GPUs where the partition has them, never more than a node holds.
                let gpus = v.partitions.iter().find(|p| p.name == self.form.partition).map_or(0, |p| p.gpus);
                if gpus > 0 {
                    ui.label("GPUs");
                    ui.add(egui::DragValue::new(&mut self.form.gpus).range(0..=gpus));
                } else {
                    self.form.gpus = 0;
                }
                ui.label("Time");
                ui.add(egui::DragValue::new(&mut self.form.minutes).range(0..=100_000).suffix(" min"));
                ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut self.form.name).hint_text("cove-job").desired_width(120.0));
            });
            if let Some(p) = v.partitions.iter().find(|p| p.name == self.form.partition) {
                let limit = if p.time_limit == "infinite" { "no time limit".to_owned() } else { format!("up to {}", p.time_limit) };
                let free = if p.up { format!("{} of {} nodes free", p.free_nodes, p.nodes) } else { "down".to_owned() };
                let gpus = if p.gpus > 0 { format!(", {} GPU{}", p.gpus, if p.gpus == 1 { "" } else { "s" }) } else { String::new() };
                ui.label(RichText::new(format!("{}: {free} · nodes of {} CPUs and {} GB{gpus} · {limit}", p.name, p.cpus, p.mem_mb / 1024)).size(12.0).color(theme::text()));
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
                    ui.add(crate::ui::kit::spinner::Spinner::new());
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
                let mods = if j.rec.spec.modules.is_empty() { lang_modules(&j.rec.spec.lang) } else { j.rec.spec.modules.as_str() };
                let mods = if mods.is_empty() { "no modules" } else { mods };
                let gpus = if j.rec.spec.gpus > 0 { format!(" · {} GPU", j.rec.spec.gpus) } else { String::new() };
                ui.label(RichText::new(format!("{} CPU{gpus} · {} · {} · {mods}", j.rec.spec.cpus, if j.rec.spec.mem_gb > 0 { format!("{} GB", j.rec.spec.mem_gb) } else { "default memory".into() }, j.rec.spec.partition)).size(12.0).color(theme::text()));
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
        if let Some(mut spec) = again {
            // A job from before modules were picked ran in its language's.
            if spec.modules.is_empty() {
                spec.modules = lang_modules(&spec.lang).to_owned();
            }
            spec.lang.clear();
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
            // What it ran from (docs/vision.md §11): the commit, and whether
            // files had changed since it.
            if !j.rec.commit.is_empty() {
                let (c, dirty) = j.rec.commit.split_once('+').map_or((j.rec.commit.as_str(), false), |(c, _)| (c, true));
                let words = if dirty { format!("from commit {c}, with changes not yet committed") } else { format!("from commit {c}") };
                ui.label(RichText::new(words).monospace().size(11.5).color(theme::text())).on_hover_text("the project's git commit when this job was submitted");
            }
            match got {
                None => {
                    ui.add(crate::ui::kit::spinner::Spinner::new());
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
        assert_eq!((needs("Rscript fit.R"), needs("# fit\npython3.13 run.py"), needs("make all"), needs("")), (Some("R"), Some("Python"), None, None));
        let job = |state: &str, reason: &str, exit| SlurmJob { state: state.into(), reason: reason.into(), exit, ..Default::default() };
        assert_eq!(job_state(&job("PENDING", "Resources", None)).1, "waiting: for free CPUs or memory");
        assert_eq!(job_state(&job("FAILED", "", Some(3))).1, "failed, exit 3");
        assert_eq!(job_state(&job("OUT_OF_MEMORY", "", None)), (State::Failed, "out of memory".into()));
    }

    #[test]
    fn the_modules_say_whether_they_give_the_program_and_what_would() {
        assert_eq!(gives("env/r4.6_py3.13-release GDAL/3.10.0", "R"), Some(true));
        assert_eq!(gives("env/R/4.6.1", "Python"), Some(false));
        assert_eq!(gives("env/Rust/1.90 cmake/3.31", "R"), Some(false));
        assert_eq!(gives("env/geo-2026", "R"), None, "a purpose set may carry R: no warning");
        assert_eq!(gives("", "Julia"), Some(false));
        let stack = Modules { env: vec!["env/R/4.6.1".into(), "env/r4.6_py3.13-release".into()], other: vec!["Julia/1.12.1".into()], ..Default::default() };
        // The project's own environment first; what is layered on it stays.
        assert_eq!(with_program("env/Rust/1.90 GDAL/3.10.0", "R", "env/R/4.6.1 CmdStan/2.36", Some(&stack)), Some("env/R/4.6.1 GDAL/3.10.0".into()));
        assert_eq!(with_program("env/Rust/1.90", "Python", "", Some(&stack)), Some("env/r4.6_py3.13-release".into()));
        assert_eq!(with_program("env/R/4.6.1", "Julia", "", Some(&stack)), Some("env/R/4.6.1 Julia/1.12.1".into()));
    }
}

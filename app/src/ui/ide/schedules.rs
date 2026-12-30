//! Jobs › Schedules: the project's commands that run by the clock
//! (host/schedule.rs), a report every weekday morning or a table every hour,
//! with what each run did and where a failure is said.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use super::jobs::{command_for, for_file, lang_modules, modules_row};
use crate::api::{FileText, Modules, Query, Schedule, ScheduleRow, ScheduleRun, Schedules};
use crate::backend::Backend;
use crate::project::cron::{self, Every, Pick};
use crate::ui::kit::theme::{self, State};

type Slot<T> = Arc<Mutex<Option<T>>>;

#[derive(Default)]
pub struct SchedulesPane {
    /// The project it was read for, and what came back.
    data: Slot<(String, Result<Schedules, String>)>,
    asked: f64,
    /// What an act answered: the page as it is after, or why not.
    did: Slot<(String, Result<Schedules, String>)>,
    doing: bool,
    error: String,
    /// The one being made (no id) or changed, and its time as chosen.
    form: Option<(Schedule, Pick)>,
    filter: String,
    /// The schedule whose runs are shown, and the run whose output is.
    open: Option<String>,
    run: Option<i64>,
    log: Slot<((String, i64), Result<FileText, String>)>,
    log_asked: f64,
    /// "Delete" pressed once on this one.
    drop: Option<String>,
    /// The alert address being typed; never the one kept.
    alert: Option<String>,
    alert_did: Slot<Result<String, String>>,
    for_path: String,
}

/// A run, in a mark and words.
pub fn run_state(r: &ScheduleRun) -> (State, String) {
    if r.ended == 0 {
        return (State::Active, "running".into());
    }
    let took = took(r.ended - r.at);
    match (r.exit, r.note.as_str()) {
        (Some(0), _) => (State::Good, format!("done in {took}")),
        (_, "stopped") => (State::Idle, format!("stopped after {took}")),
        (Some(c), "") => (State::Failed, format!("failed, exit {c}, after {took}")),
        (_, n) => (State::Failed, n.to_owned()),
    }
}

fn took(secs: i64) -> String {
    match secs.max(0) {
        s @ 0..=89 => format!("{s} s"),
        s @ 90..=5399 => format!("{} min", (s + 30) / 60),
        s => format!("{} h {} min", s / 3600, s % 3600 / 60),
    }
}

fn by_words(by: &str) -> &'static str {
    match by {
        "late" => "late: it was due while this machine was off",
        "schedule" => "on schedule",
        _ => "started by you",
    }
}

impl SchedulesPane {
    fn act(&mut self, ctx: &egui::Context, backend: &Backend, path: &str, op: &str, id: &str, spec: Option<Schedule>) {
        self.doing = true;
        self.error.clear();
        let (slot, key) = (self.did.clone(), path.to_owned());
        backend.query(Query::ScheduleAct { path: path.to_owned(), op: op.to_owned(), id: id.to_owned(), spec }, ctx, move |r: Result<Schedules, String>| *slot.lock().unwrap() = Some((key, r)));
    }

    fn poll(&mut self, ctx: &egui::Context, backend: &Backend, path: &str) {
        if let Some((p, r)) = self.did.lock().unwrap().take() {
            self.doing = false;
            match r {
                Ok(v) if p == path => {
                    if self.form.as_ref().is_some_and(|(s, _)| v.rows.iter().any(|r| (r.spec.id == s.id || s.id.is_empty()) && r.spec.command == s.command.trim())) {
                        self.form = None;
                    }
                    *self.data.lock().unwrap() = Some((p, Ok(v)));
                }
                Ok(_) => {}
                Err(e) => self.error = e,
            }
        }
        let now = ctx.input(|i| i.time);
        let (fresh, busy) = match &*self.data.lock().unwrap() {
            Some((p, r)) if p == path => (true, r.as_ref().is_ok_and(|v| v.rows.iter().any(|r| r.going))),
            _ => (false, false),
        };
        let every = if busy { 2.0 } else { 8.0 };
        if self.doing || (fresh && now - self.asked < every) || (!fresh && self.asked > 0.0 && now - self.asked < 2.0) {
            return;
        }
        self.asked = now;
        let (slot, key) = (self.data.clone(), path.to_owned());
        backend.query(Query::Schedules { path: path.to_owned() }, ctx, move |r: Result<Schedules, String>| *slot.lock().unwrap() = Some((key, r)));
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(every));
    }

    /// `env`: the modules the project runs in; `file`: the editor's file,
    /// offered as the command.
    #[allow(clippy::too_many_arguments)]
    pub fn ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, path: &str, env: &str, file: Option<&str>, stack: &Option<Modules>) {
        if self.for_path != path {
            *self = SchedulesPane { for_path: path.to_owned(), ..Default::default() };
        }
        self.poll(ctx, backend, path);
        let got = self.data.lock().unwrap().clone().filter(|(p, _)| p == path).map(|(_, r)| r);
        let v = match got {
            None => {
                ui.add_space(12.0);
                ui.vertical_centered(|ui| ui.add(crate::ui::kit::spinner::Spinner::new()));
                return;
            }
            Some(Err(e)) => {
                theme::state_mark(ui, State::Failed, &e);
                return;
            }
            Some(Ok(v)) => v,
        };
        egui::ScrollArea::vertical().id_salt("schedules").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(6.0);
            if !self.error.is_empty() {
                theme::state_mark(ui, State::Failed, &self.error);
            }
            if !v.looked && !v.rows.is_empty() {
                ui.horizontal_wrapped(|ui| {
                    theme::state_mark(ui, State::Attention, "These came with the project and do not run on this machine yet");
                    if ui.add_enabled(!self.doing, theme::primary_button("Run them here")).clicked() {
                        self.act(ctx, backend, path, "here", "", None);
                    }
                });
                ui.add_space(6.0);
            }
            if self.form.is_some() {
                self.form_ui(ui, ctx, backend, path, env, file, stack);
            } else {
                ui.horizontal(|ui| {
                    if ui.add(theme::primary_button("New schedule")).clicked() {
                        self.form = Some((self.fresh(&v, env, None, stack), Pick::default()));
                    }
                    if let Some((f, _)) = file.and_then(|f| Some((f, command_for(f)?))) {
                        if ui.button(format!("Schedule {}", f.rsplit('/').next().unwrap_or(f))).clicked() {
                            self.form = Some((self.fresh(&v, env, Some(f), stack), Pick::default()));
                        }
                    }
                });
            }
            ui.add_space(10.0);
            if v.rows.is_empty() {
                if self.form.is_none() {
                    theme::empty(ui, "Nothing runs on a schedule yet", "Render a report every weekday morning, or refresh a table every hour. On a server it runs with your browser closed; on your own computer, while Cove is open.");
                }
            } else {
                for r in &v.rows {
                    self.row_ui(ui, ctx, backend, path, r, &v);
                }
                ui.add_space(10.0);
                self.alerts_ui(ui, ctx, backend, &v);
            }
        });
    }

    fn fresh(&self, v: &Schedules, env: &str, file: Option<&str>, stack: &Option<Modules>) -> Schedule {
        // A project that names no environment gets the stack's R and Python set,
        // where this machine's stack has it.
        let set = lang_modules("r");
        let modules = match env.trim() {
            "" if stack.as_ref().is_some_and(|m| m.env.iter().any(|e| e == set)) => set,
            e => e,
        };
        let mut s = Schedule { modules: modules.to_owned(), zone: v.zone.clone(), minutes: 60, on: true, alert: true, ..Default::default() };
        if let Some((name, command, modules)) = file.and_then(|f| for_file(f, &s.modules, env, stack)) {
            (s.name, s.command, s.modules) = (name, command, modules);
        }
        s
    }

    #[allow(clippy::too_many_arguments)]
    fn form_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, path: &str, env: &str, file: Option<&str>, stack: &Option<Modules>) {
        let Some((mut s, mut pick)) = self.form.take() else { return };
        let (mut save, mut keep) = (false, true);
        egui::Frame::new().fill(theme::surface()).stroke(egui::Stroke::new(1.0, theme::moss())).corner_radius(8).inner_margin(10).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(RichText::new(if s.id.is_empty() { "New schedule" } else { "Change the schedule" }).size(14.0).strong().color(theme::text_strong()));
                if let Some((f, (_, cmd))) = file.and_then(|f| Some((f, command_for(f)?))) {
                    if s.command != cmd && ui.button(format!("Run {}", f.rsplit('/').next().unwrap_or(f))).on_hover_text(format!("the command becomes: {cmd}")).clicked() {
                        if let Some((name, command, modules)) = for_file(f, &s.modules, env, stack) {
                            (s.name, s.command, s.modules) = (name, command, modules);
                        }
                    }
                }
            });
            ui.add(egui::TextEdit::multiline(&mut s.command).hint_text("quarto render report.qmd   (runs in the project's folder)").font(egui::FontId::monospace(12.5)).desired_rows(2).desired_width(f32::INFINITY));
            modules_row(ui, "schedule-modules", &mut s.modules, &s.command, env, stack, &mut self.filter);
            ui.horizontal_wrapped(|ui| {
                ui.label("Every");
                egui::ComboBox::from_id_salt("sched-every").selected_text(pick.every.word()).show_ui(ui, |ui| {
                    for e in Every::ALL {
                        ui.selectable_value(&mut pick.every, e, e.word());
                    }
                });
                match pick.every {
                    Every::Custom => {
                        ui.add(egui::TextEdit::singleline(&mut s.when).font(egui::FontId::monospace(12.5)).hint_text("*/15 8-18 * * 1-5").desired_width(150.0)).on_hover_text("minute, hour, day of month, month, day of week");
                    }
                    Every::Week => {
                        ui.label("on");
                        egui::ComboBox::from_id_salt("sched-day").selected_text(cron::weekday(pick.weekday)).show_ui(ui, |ui| {
                            for d in [1, 2, 3, 4, 5, 6, 0] {
                                ui.selectable_value(&mut pick.weekday, d, cron::weekday(d));
                            }
                        });
                    }
                    Every::Month => {
                        ui.label("on day");
                        ui.add(egui::DragValue::new(&mut pick.day).range(1..=31)).on_hover_text("a month without that day is skipped");
                    }
                    _ => {}
                }
                let two = |n: f64, _: std::ops::RangeInclusive<usize>| format!("{n:02}");
                if pick.every != Every::Custom {
                    ui.label("at");
                    if pick.every != Every::Hour {
                        ui.add(egui::DragValue::new(&mut pick.hour).range(0..=23).custom_formatter(two));
                    }
                    ui.label(":");
                    ui.add(egui::DragValue::new(&mut pick.minute).range(0..=59).custom_formatter(two));
                }
                ui.label("Time zone");
                ui.add(egui::TextEdit::singleline(&mut s.zone).hint_text("Europe/Paris").desired_width(150.0));
            });
            if let Some(l) = pick.line() {
                s.when = l;
            }
            ui.horizontal_wrapped(|ui| {
                ui.label("Name");
                ui.add(egui::TextEdit::singleline(&mut s.name).hint_text("Weekly sales report").desired_width(180.0));
                ui.label("Ends after");
                ui.add(egui::DragValue::new(&mut s.minutes).range(1..=1440).suffix(" min"));
                ui.checkbox(&mut s.alert, "Alert when it fails");
            });
            let wrong = cron::parse(&s.when).err();
            if let Some(e) = wrong.as_ref().filter(|_| !s.when.is_empty()) {
                theme::state_mark(ui, State::Attention, e);
            }
            ui.horizontal(|ui| {
                if ui.add_enabled(!self.doing && wrong.is_none() && !s.command.trim().is_empty(), theme::primary_button("Save")).clicked() {
                    save = true;
                }
                if ui.button("Cancel").clicked() {
                    keep = false;
                }
                if self.doing {
                    ui.add(crate::ui::kit::spinner::Spinner::new());
                }
            });
        });
        if save {
            self.act(ctx, backend, path, "save", &s.id.clone(), Some(s.clone()));
        }
        if keep {
            self.form = Some((s, pick));
        }
    }

    fn row_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, path: &str, r: &ScheduleRow, v: &Schedules) {
        let s = &r.spec;
        let on = self.open.as_deref() == Some(s.id.as_str());
        ui.horizontal_wrapped(|ui| {
            if ui.add(egui::Button::selectable(on, RichText::new(&s.name).strong().color(theme::text_strong()))).on_hover_text(&s.command).clicked() {
                self.open = (!on).then(|| s.id.clone());
                self.run = None;
            }
            let zone = if s.zone == v.zone { String::new() } else { format!(" ({})", s.zone) };
            ui.label(RichText::new(format!("{}{zone}", cron::words(&s.when))).color(theme::text()));
            if !r.wrong.is_empty() {
                theme::state_mark(ui, State::Failed, &r.wrong);
            } else if !s.on {
                theme::state_mark(ui, State::Idle, "off");
            } else if !r.next.is_empty() {
                ui.label(RichText::new(format!("next {}", r.next)).color(theme::text()));
            }
        });
        ui.horizontal_wrapped(|ui| {
            match r.runs.first() {
                Some(last) => {
                    let (st, words) = run_state(last);
                    theme::state_mark(ui, st, &format!("{}: {words}", last.words));
                }
                None => {
                    theme::state_mark(ui, State::Idle, "has not run yet");
                }
            }
            if r.going {
                if ui.small_button("Stop").clicked() {
                    self.act(ctx, backend, path, "stop", &s.id, None);
                }
            } else if ui.add_enabled(!self.doing, egui::Button::new("Run now").small()).clicked() {
                self.act(ctx, backend, path, "run", &s.id, None);
                self.open = Some(s.id.clone());
                self.run = None;
            }
            if ui.small_button("Change").clicked() {
                self.form = Some((s.clone(), Pick::of(&s.when)));
            }
            if ui.add_enabled(!self.doing, egui::Button::new(if s.on { "Turn off" } else { "Turn on" }).small()).clicked() {
                self.act(ctx, backend, path, "save", &s.id, Some(Schedule { on: !s.on, ..s.clone() }));
            }
            if self.drop.as_deref() == Some(s.id.as_str()) {
                if ui.small_button("Delete it and its runs").clicked() {
                    self.act(ctx, backend, path, "drop", &s.id, None);
                    self.drop = None;
                }
                if ui.small_button("Keep").clicked() {
                    self.drop = None;
                }
            } else if !r.going && ui.small_button("Delete").clicked() {
                self.drop = Some(s.id.clone());
            }
        });
        if on {
            self.runs_ui(ui, ctx, backend, path, r);
        }
        ui.add_space(4.0);
        ui.separator();
    }

    fn runs_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, path: &str, r: &ScheduleRow) {
        let Some(shown) = self.run.and_then(|at| r.runs.iter().find(|x| x.at == at)).or(r.runs.first()) else { return };
        for x in &r.runs {
            let (st, words) = run_state(x);
            ui.horizontal(|ui| {
                theme::state_mark(ui, st, &words);
                if ui.add(egui::Button::selectable(x.at == shown.at, RichText::new(&x.words).monospace().size(12.0))).on_hover_text(by_words(&x.by)).clicked() {
                    self.run = Some(x.at);
                }
                if !x.alert.is_empty() {
                    ui.label(RichText::new(format!("alert {}", x.alert)).size(12.0).color(theme::text()));
                }
            });
        }
        let now = ctx.input(|i| i.time);
        let key = (r.spec.id.clone(), shown.at);
        let live = shown.ended == 0;
        let have = self.log.lock().unwrap().as_ref().is_some_and(|(k, _)| *k == key);
        // Once more a while after it ended, for its last lines.
        if (!have && now - self.log_asked > 0.3) || (live && now - self.log_asked > 1.5) || (now - self.log_asked > 8.0) {
            self.log_asked = now;
            let (slot, k) = (self.log.clone(), key.clone());
            backend.query(Query::ScheduleLog { path: path.to_owned(), id: key.0.clone(), at: key.1 }, ctx, move |t: Result<FileText, String>| *slot.lock().unwrap() = Some((k, t)));
        }
        if live || !have {
            ctx.request_repaint_after(std::time::Duration::from_millis(500));
        }
        let got = self.log.lock().unwrap().clone().filter(|(k, _)| *k == key).map(|(_, t)| t);
        egui::Frame::new().fill(theme::bg()).stroke(egui::Stroke::new(1.0, theme::moss())).corner_radius(6).inner_margin(8).show(ui, |ui| {
            ui.set_width(ui.available_width());
            // What ran, which the schedule may have changed since.
            let mut head = shown.command.clone();
            if !shown.commit.is_empty() {
                let (c, dirty) = shown.commit.split_once('+').map_or((shown.commit.as_str(), ""), |(c, _)| (c, ", with changes not yet committed"));
                head += &format!("\nfrom commit {c}{dirty}");
            }
            ui.label(RichText::new(head).monospace().size(12.0).color(theme::text_strong()));
            match got {
                None => {
                    ui.add(crate::ui::kit::spinner::Spinner::new());
                }
                Some(Err(e)) => {
                    theme::state_mark(ui, State::Failed, &e);
                }
                Some(Ok(f)) if f.text.is_empty() => {
                    ui.label(RichText::new("No output.").color(theme::text()));
                }
                Some(Ok(f)) => {
                    theme::log_scroll(egui::ScrollArea::both().id_salt(("schedule-log", &key.0, key.1)).max_height(320.0).auto_shrink([false, true]).stick_to_bottom(true), ui, |ui| {
                        theme::selectable_job(ui, crate::ui::kit::ansi::job(&f.text, egui::FontId::monospace(11.5), theme::text()), false);
                    });
                }
            }
        });
    }

    /// Where failures are said. One address for all of a person's schedules;
    /// the page only ever knows its host.
    fn alerts_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, v: &Schedules) {
        if let Some(r) = self.alert_did.lock().unwrap().take() {
            self.doing = false;
            self.asked = 0.0;
            match r {
                Ok(_) => (self.alert, self.error) = (None, String::new()),
                Err(e) => self.error = e,
            }
        }
        let mut send = None;
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Alerts").strong().color(theme::text_strong()));
            if let Some(url) = &mut self.alert {
                ui.add(egui::TextEdit::singleline(url).password(true).hint_text("https://hooks.slack.com/services/...").desired_width(300.0));
                if ui.add_enabled(!self.doing && !url.trim().is_empty(), theme::primary_button("Send a test and keep it")).clicked() {
                    send = Some(url.clone());
                }
                if ui.button("Cancel").clicked() {
                    self.alert = None;
                }
                return;
            }
            if v.alerts.is_empty() {
                let wants = v.rows.iter().any(|r| r.spec.alert && r.spec.on);
                theme::state_mark(ui, if wants { State::Attention } else { State::Idle }, "Failed runs are shown here only");
            } else {
                theme::state_mark(ui, State::Good, &format!("Failed runs are said to {}", v.alerts));
            }
            if ui.button(if v.alerts.is_empty() { "Send them to a chat" } else { "Change" }).on_hover_text("an incoming webhook of Slack, Mattermost or Teams; it says which schedule failed, never its output").clicked() {
                self.alert = Some(String::new());
            }
            if !v.alerts.is_empty() && ui.button("Stop alerts").clicked() {
                send = Some(String::new());
            }
        });
        if let Some(value) = send {
            self.doing = true;
            self.error.clear();
            let slot = self.alert_did.clone();
            backend.query(Query::ScheduleAlerts { value }, ctx, move |r: Result<String, String>| *slot.lock().unwrap() = Some(r));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_reads_in_words() {
        let r = |ended, exit, note: &str| ScheduleRun { at: 100, ended, exit, note: note.into(), ..Default::default() };
        assert_eq!(run_state(&r(0, None, "")), (State::Active, "running".into()));
        assert_eq!(run_state(&r(142, Some(0), "")).1, "done in 42 s");
        assert_eq!(run_state(&r(400, Some(2), "")).1, "failed, exit 2, after 5 min");
        assert_eq!(run_state(&r(400, Some(143), "stopped")).0, State::Idle);
        assert_eq!(run_state(&r(7300, Some(143), "ended after its limit of 120 min")), (State::Failed, "ended after its limit of 120 min".into()));
        assert_eq!(took(7300), "2 h 1 min");
    }
}

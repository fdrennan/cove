//! Background jobs: every job this session runs for the person - Publish,
//! Build, Start and Stop, Render, Push, an install - in one window, a list
//! on the left and the picked job's whole log beside it (operator,
//! 2026-12-04: "logs are squished, lets make sure to have these in a
//! background job window and any jobs we may run in the background for the
//! user should show up in something like that, pull up the background job
//! window when this runs").
//!
//! The jobs are host::stack::jobs's; this only reads them (Query::Jobs) and
//! stops one (Query::JobStop). Anything that starts a job calls `show_job`
//! to bring the window up on it. Drawn like Messages: no title bar, the
//! pane's hairline, 12 px corners.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use crate::api::{JobView, Query};
use crate::backend::Backend;
use crate::ui::kit::icons::{ctl, Ctl, Glyph};
use crate::ui::kit::{bar, theme};

type Slot<T> = Arc<Mutex<Option<T>>>;

const CLOSE: Ctl = Ctl::new(Glyph::Close, "Close", "close the window · Esc - the jobs keep running");
const STOP: Ctl = Ctl::new(Glyph::Halt, "Stop", "stop this job and everything it started");
const COPY: Ctl = Ctl::new(Glyph::Copy, "Copy log", "copy the whole log");

#[derive(Default)]
pub struct Background {
    pub open: bool,
    /// The job shown beside the list, by its kind.
    picked: String,
    list: Slot<Result<Vec<JobView>, String>>,
    asked: f64,
    busy: Arc<Mutex<bool>>,
}

fn want_id() -> egui::Id {
    egui::Id::new("background-jobs-open")
}

/// Bring the window up on job `kind` (its slot in host::stack::jobs): what
/// Publish and every other starter calls once its job is going.
pub fn show_job(ctx: &egui::Context, kind: &str) {
    ctx.data_mut(|d| d.insert_temp(want_id(), kind.to_owned()));
}

fn now() -> u64 {
    crate::ui::software::now_secs().max(0) as u64
}

fn took(j: &JobView) -> String {
    if j.started == 0 {
        return String::new();
    }
    let end = if j.running || j.ended == 0 { now() } else { j.ended };
    let s = end.saturating_sub(j.started);
    if s < 60 { format!("{s} s") } else if s < 3600 { format!("{}:{:02}", s / 60, s % 60) } else { format!("{} h {} min", s / 3600, s % 3600 / 60) }
}

/// A job's state as a mark and a word: never a colour alone.
fn state(j: &JobView) -> (theme::State, &'static str) {
    match (j.running, j.ok) {
        (true, _) => (theme::State::Active, "running"),
        (false, Some(true)) => (theme::State::Good, "done"),
        (false, Some(false)) => (theme::State::Failed, "failed"),
        _ => (theme::State::Idle, "waiting"),
    }
}

/// The last web address a job printed (a publish's content, a deploy's
/// site): offered as Open once it has ended.
fn address(lines: &[String]) -> Option<String> {
    lines.iter().rev().take(40).flat_map(|l| l.split_whitespace().rev()).map(|w| w.trim_matches(|c: char| "<>()[]\"',.".contains(c))).find(|w| w.starts_with("https://") && !w.contains("://api.") && !w.contains("://login.")).map(str::to_owned)
}

impl Background {
    /// How many are running, as last asked.
    pub fn running(&self) -> usize {
        match &*self.list.lock().unwrap() {
            Some(Ok(v)) => v.iter().filter(|j| j.running).count(),
            _ => 0,
        }
    }

    /// Whether this session has run any job at all.
    pub fn any(&self) -> bool {
        matches!(&*self.list.lock().unwrap(), Some(Ok(v)) if !v.is_empty())
    }

    /// Ask for the jobs: every second while the window is open or one runs,
    /// every ten otherwise (the status bar's count).
    pub fn tick(&mut self, ctx: &egui::Context, backend: &Backend) {
        if let Some(kind) = ctx.data_mut(|d| d.remove_temp::<String>(want_id())) {
            self.open = true;
            self.picked = kind;
            self.asked = f64::NEG_INFINITY;
        }
        let t = ctx.input(|i| i.time);
        let every = if self.open || self.running() > 0 { 1.0 } else { 10.0 };
        if t - self.asked < every || *self.busy.lock().unwrap() {
            return;
        }
        self.asked = t;
        *self.busy.lock().unwrap() = true;
        let (slot, busy) = (self.list.clone(), self.busy.clone());
        backend.query(Query::Jobs { open: self.picked.clone() }, ctx, move |r: Result<Vec<JobView>, String>| {
            *slot.lock().unwrap() = Some(r);
            *busy.lock().unwrap() = false;
        });
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(every));
    }

    pub fn show(&mut self, ctx: &egui::Context, backend: &Backend) {
        if !self.open {
            return;
        }
        let screen = ctx.content_rect();
        let phone = screen.width() < 600.0;
        let w = (screen.width() - if phone { 12.0 } else { 48.0 }).min(1100.0);
        let h = if phone { screen.height() - 76.0 } else { (screen.height() - 120.0).min(720.0) };
        let mut window = egui::Window::new("Background jobs").id(egui::Id::new("background-jobs")).order(egui::Order::Foreground).collapsible(false).title_bar(false);
        window = if phone { window.resizable(false).fixed_size([w, h]).anchor(egui::Align2::CENTER_TOP, [0.0, 40.0]) } else { window.resizable(true).default_size([w, h]).min_size([560.0f32.min(w), 360.0f32.min(h)]) };
        let list = self.list.lock().unwrap().clone();
        let mut close = false;
        let mut stop: Option<String> = None;
        window.frame(egui::Frame::new().fill(theme::bg()).stroke(egui::Stroke::new(1.0, theme::pane_brd())).corner_radius(12).inner_margin(egui::Margin::same(14))).show(ctx, |ui| {
            ui.set_min_size(egui::vec2(w - 30.0, (h - 30.0).max(300.0)));
            // The head: what it is, how many run, and the way out.
            ui.horizontal(|ui| {
                ui.label(RichText::new("Background jobs").font(theme::display(17.0)).color(theme::text_strong()));
                let n = self.running();
                if n > 0 {
                    theme::state_mark(ui, theme::State::Active, &format!("{n} running"));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close |= bar::button(ui, &CLOSE, bar::Weight::Icon).clicked();
                });
            });
            ui.add_space(8.0);
            let jobs = match list {
                None => {
                    ui.spinner();
                    return;
                }
                Some(Err(e)) => {
                    theme::state_mark(ui, theme::State::Failed, &format!("Could not list the jobs: {e}"));
                    return;
                }
                Some(Ok(v)) => v,
            };
            if jobs.is_empty() {
                ui.add_space(20.0);
                ui.label(RichText::new("Nothing has run in the background yet. Publish, Build, Start, Render and Push show here while they run, with their whole log.").size(14.0).color(theme::text()));
                return;
            }
            if !jobs.iter().any(|j| j.kind == self.picked) {
                self.picked = jobs[0].kind.clone();
            }
            let body = ui.available_rect_before_wrap();
            let list_w = if phone { body.width() } else { (body.width() * 0.3).clamp(220.0, 320.0) };
            let (left, right) = if phone {
                let split = body.top() + (body.height() * 0.32).min(200.0);
                (egui::Rect::from_min_max(body.min, egui::pos2(body.right(), split)), egui::Rect::from_min_max(egui::pos2(body.left(), split + 8.0), body.max))
            } else {
                (egui::Rect::from_min_max(body.min, egui::pos2(body.left() + list_w, body.bottom())), egui::Rect::from_min_max(egui::pos2(body.left() + list_w + 12.0, body.top()), body.max))
            };
            // The list: one row a job, its mark, its words and how long.
            let mut l = ui.new_child(egui::UiBuilder::new().max_rect(left).layout(egui::Layout::top_down(egui::Align::Min)));
            egui::ScrollArea::vertical().id_salt("background-list").auto_shrink([false, false]).show(&mut l, |ui| {
                for j in &jobs {
                    let on = j.kind == self.picked;
                    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 52.0), egui::Sense::click());
                    let p = ui.painter();
                    if on {
                        p.rect_filled(rect, 8.0, theme::surface_hi());
                        // The picked one has a bar at its edge and bold words, never a hue alone.
                        p.rect_filled(egui::Rect::from_min_size(rect.min + egui::vec2(0.0, 8.0), egui::vec2(3.0, rect.height() - 16.0)), 1.5, theme::primary());
                    } else if resp.hovered() {
                        p.rect_filled(rect, 8.0, theme::surface());
                    }
                    let mut row = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink2(egui::vec2(12.0, 6.0))).layout(egui::Layout::top_down(egui::Align::Min)));
                    row.spacing_mut().item_spacing.y = 2.0;
                    let title = RichText::new(&j.what).size(13.5).color(theme::text_strong());
                    row.add(egui::Label::new(if on { title.strong() } else { title }).truncate().selectable(false));
                    row.horizontal(|ui| {
                        let (st, word) = state(j);
                        theme::state_mark(ui, st, word);
                        ui.label(RichText::new(took(j)).size(12.5).color(theme::text()));
                    });
                    if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                        self.picked = j.kind.clone();
                        self.asked = f64::NEG_INFINITY;
                    }
                }
            });
            if !phone {
                ui.painter().vline(left.right() + 6.0, left.y_range(), egui::Stroke::new(1.0, theme::pane_brd()));
            }
            // The picked job: what, its state, Stop or Open, then its log.
            let Some(j) = jobs.iter().find(|j| j.kind == self.picked) else { return };
            let mut r = ui.new_child(egui::UiBuilder::new().max_rect(right).layout(egui::Layout::top_down(egui::Align::Min)));
            r.horizontal(|ui| {
                ui.label(RichText::new(&j.what).font(theme::display(15.0)).color(theme::text_strong()));
                let (st, word) = state(j);
                theme::state_mark(ui, st, &format!("{word} · {}", took(j)));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if bar::button(ui, &COPY, bar::Weight::Icon).clicked() {
                        ui.ctx().copy_text(j.lines.join("\n"));
                    }
                    if j.running && bar::button(ui, &STOP, bar::Weight::Secondary).clicked() {
                        stop = Some(j.kind.clone());
                    }
                    if !j.running {
                        if let Some(url) = address(&j.lines) {
                            if bar::button(ui, &ctl::OPEN_OUT.tip("open the address it ended with in a new tab"), bar::Weight::Secondary).on_hover_text(&url).clicked() {
                                crate::ui::kit::links::new_tab(ui.ctx(), url);
                            }
                        }
                    }
                });
            });
            if j.ok == Some(false) {
                r.add(egui::Label::new(RichText::new(j.why()).size(13.0).color(theme::text_strong())).wrap());
            }
            r.add_space(6.0);
            let log = r.available_rect_before_wrap();
            r.painter().rect_filled(log, 8.0, theme::surface());
            let mut inner = r.new_child(egui::UiBuilder::new().max_rect(log.shrink(10.0)).layout(egui::Layout::top_down(egui::Align::Min)));
            theme::log_scroll(egui::ScrollArea::both().id_salt(("background-log", j.kind.clone())).auto_shrink([false, false]).stick_to_bottom(true), &mut inner, |ui| {
                if j.lines.is_empty() {
                    ui.label(RichText::new(if j.running { "Started; nothing printed yet." } else { "It printed nothing." }).size(13.0).color(theme::text()));
                } else {
                    theme::selectable_lines(ui, &j.lines, egui::FontId::monospace(12.5), theme::text(), false);
                }
            });
        });
        if let Some(kind) = stop {
            backend.query(Query::JobStop { kind }, ctx, |_: Result<bool, String>| {});
            self.asked = f64::NEG_INFINITY;
        }
        if close || ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.open = false;
        }
    }
}

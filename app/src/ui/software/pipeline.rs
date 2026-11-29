//! Builds › Pipeline: where every package of an environment set is, from
//! being asked for to being loaded (operator, 2026-11-29: "submit packages for
//! build and ... easily understand in what process or state it is in ... a)
//! not built yet b) building (where) c) stored where ... visual almost like
//! ops.ndexr.io is but for builds").
//!
//! Three readings of data the stack already keeps, put side by side:
//! - the set's six stages, judged on the server (pkgflow.rs `stages`): planned
//!   in the kit's manifest, built, published to S3, synced, installed here, on
//!   CVMFS - each a tile with its number, where and when, and the command that
//!   fixes it when it is behind;
//! - every package as one cell coloured by how far it has got (`Stage`), from
//!   PackageFlow's rows (manifest, S3, this host's library) and the catalog's
//!   build steps (running, failed, done, and on which machine);
//! - one package's journey: each stage with where it is and when.
//!
//! Submitting is a request to the ndexr team ("Build package: <name> into
//! <set>"), so it has a status and a thread in Messages; the map shows it as
//! submitted until the manifest has it, and from then on as the stages say.

use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText};

use super::{stamp, Catalog, PkgBuild};
use crate::api::{InboxView, PackageFlow, PfRow, PfSet, PfStage, Query, RequestView};
use crate::backend::Backend;
use crate::ui::kit::theme;

type Slot<T> = Arc<Mutex<Option<T>>>;

/// What a submitted package's request is called, so it is found again.
const SUBMIT_PREFIX: &str = "Build package: ";

/// How far a package has got, in order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Stage {
    /// Asked for (a request), not in the manifest yet.
    Submitted,
    /// In the manifest (or a dependency of one), no build recorded.
    Planned,
    Failed,
    Building,
    /// Built on a machine, not in the public repo yet.
    Built,
    /// In the public repo (S3, repo.ndexr.io), not installed on this machine.
    Published,
    /// Installed in this machine's library: `ml env/<set>` loads it.
    Here,
}

impl Stage {
    pub const ALL: [Stage; 7] = [Stage::Submitted, Stage::Planned, Stage::Failed, Stage::Building, Stage::Built, Stage::Published, Stage::Here];

    pub fn word(self) -> &'static str {
        match self {
            Stage::Submitted => "submitted",
            Stage::Planned => "not built yet",
            Stage::Failed => "failed",
            Stage::Building => "building",
            Stage::Built => "built",
            Stage::Published => "published",
            Stage::Here => "on this machine",
        }
    }

    /// How far along, as how much of a cell is filled: progress read as a
    /// shape, whatever colours a person tells apart (2026-11-29).
    fn fill(self) -> f32 {
        match self {
            Stage::Submitted | Stage::Planned => 0.0,
            Stage::Built => 0.34,
            Stage::Published => 0.67,
            Stage::Failed | Stage::Building | Stage::Here => 1.0,
        }
    }

    fn color(self) -> Color32 {
        match self {
            Stage::Submitted => Color32::from_rgb(168, 130, 235),
            Stage::Planned => Color32::from_rgb(120, 128, 140),
            Stage::Failed => theme::alt(),
            Stage::Building => theme::amber(),
            Stage::Built => Color32::from_rgb(90, 150, 230),
            Stage::Published => Color32::from_rgb(60, 180, 190),
            Stage::Here => theme::ok(),
        }
    }
}

/// A package's stage from its row and its builds for this set (newest first):
/// running beats everything; installed here, then published, beat what the
/// last build said; a failed last build beats an older success.
pub fn stage_of(row: &PfRow, builds: &[PkgBuild]) -> Stage {
    if builds.iter().any(|b| b.status == b'r') {
        return Stage::Building;
    }
    if !row.local.is_empty() {
        return Stage::Here;
    }
    if !row.published.is_empty() {
        return Stage::Published;
    }
    match builds.iter().find(|b| b.status == b'd' || b.status == b'f').map(|b| b.status) {
        Some(b'f') => Stage::Failed,
        Some(_) => Stage::Built,
        None => Stage::Planned,
    }
}

/// A request that submits a package: (name, version or "", set).
pub fn parse_submission(what: &str) -> Option<(String, String, String)> {
    let rest = what.strip_prefix(SUBMIT_PREFIX)?;
    let (pkg, set) = rest.split_once(" into ")?;
    let mut it = pkg.split_whitespace();
    let name = it.next()?.to_owned();
    let version = it.next().unwrap_or("").to_owned();
    Some((name, version, set.trim().to_owned()))
}

pub fn submission_words(name: &str, version: &str, set: &str) -> String {
    let v = version.trim();
    format!("{SUBMIT_PREFIX}{}{}{} into {set}", name.trim(), if v.is_empty() { "" } else { " " }, v)
}

/// One package cell: outlined; filled from the foot as far as it has got;
/// a ✕ when it failed, a dot while it builds. Planned and submitted are
/// outlines alone, submitted with a gap in its outline.
fn paint_cell(p: &egui::Painter, r: egui::Rect, st: Stage) {
    let c = st.color();
    let fill = st.fill();
    if fill > 0.0 {
        let top = r.bottom() - r.height() * fill;
        p.rect_filled(egui::Rect::from_min_max(egui::pos2(r.left(), top), r.max), 2.0, c);
    }
    p.rect_stroke(r.shrink(0.5), 2.0, egui::Stroke::new(1.5, c), egui::StrokeKind::Inside);
    let ink = if theme::is_light() { Color32::WHITE } else { Color32::from_rgb(12, 14, 18) };
    let k = r.width() * 0.28;
    match st {
        Stage::Failed => {
            p.line_segment([r.center() + egui::vec2(-k, -k), r.center() + egui::vec2(k, k)], egui::Stroke::new(2.0, ink));
            p.line_segment([r.center() + egui::vec2(-k, k), r.center() + egui::vec2(k, -k)], egui::Stroke::new(2.0, ink));
        }
        Stage::Building => {
            p.circle_filled(r.center(), r.width() * 0.2, ink);
        }
        Stage::Submitted => {
            // A gap in the top edge: asked for, not yet taken in.
            p.line_segment([egui::pos2(r.center().x - k, r.top() + 0.5), egui::pos2(r.center().x + k, r.top() + 0.5)], egui::Stroke::new(2.5, theme::bg()));
        }
        _ => {}
    }
}

#[derive(Default)]
pub struct Pipeline {
    set: String,
    flow: Slot<Result<PackageFlow, String>>,
    /// The (set, package) the flow in hand was asked for, and when.
    asked: Option<(String, String)>,
    asked_at: f64,
    requests: Slot<Result<InboxView, String>>,
    requests_at: f64,
    pick: Option<String>,
    only: Option<Stage>,
    find: String,
    submit_open: bool,
    sub_name: String,
    sub_version: String,
    sub_why: String,
    sent: Slot<Result<String, String>>,
}

impl Pipeline {
    fn ask(&mut self, backend: &Backend, ctx: &egui::Context, now: f64) {
        let want = (self.set.clone(), self.pick.clone().unwrap_or_default());
        let busy = self.asked.as_ref() == Some(&want) && self.flow.lock().unwrap().is_none();
        if busy {
            return;
        }
        // The set's flow reads S3 and the library: every 60 s at most, and
        // at once when the set or the package picked changes.
        if self.asked.as_ref() == Some(&want) && now - self.asked_at < 60.0 {
            return;
        }
        self.asked = Some(want.clone());
        self.asked_at = now;
        let (slot, c) = (self.flow.clone(), ctx.clone());
        backend.query(Query::PackageFlow { set: want.0, package: want.1 }, ctx, move |r: Result<PackageFlow, String>| {
            *slot.lock().unwrap() = Some(r);
            c.request_repaint();
        });
        if now - self.requests_at > 60.0 {
            self.requests_at = now;
            let (slot, c) = (self.requests.clone(), ctx.clone());
            backend.query(Query::Inbox { all: true, chat: String::new(), find: String::new() }, ctx, move |r: Result<InboxView, String>| {
                *slot.lock().unwrap() = Some(r);
                c.request_repaint();
            });
        }
    }

    /// The submissions on record for `set`: (name, version, request).
    fn submissions(&self, set: &str) -> Vec<(String, String, RequestView)> {
        let Some(Ok(v)) = &*self.requests.lock().unwrap() else { return Vec::new() };
        v.requests
            .iter()
            .filter(|r| r.domain == "ndexr.ndexr.io")
            .filter_map(|r| parse_submission(&r.what).filter(|(_, _, s)| s == set).map(|(n, ver, _)| (n, ver, r.clone())))
            .collect()
    }

    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, cat: Option<&Catalog>) {
        let now = ctx.input(|i| i.time);
        let flow = self.flow.lock().unwrap().clone();
        // The first answer names the sets: start on the largest.
        if self.set.is_empty() {
            if let Some(Ok(f)) = &flow {
                if let Some(s) = f.sets.iter().filter(|s| s.records > 0 && !s.set.contains('_')).max_by_key(|s| s.records) {
                    self.set = s.set.clone();
                }
            }
        }
        self.ask(backend, ctx, now);
        let f = match &flow {
            Some(Ok(f)) => f.clone(),
            Some(Err(e)) => {
                ui.label(RichText::new(format!("The pipeline could not be read: {e}")).size(13.0).color(theme::alt()));
                return;
            }
            None => {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Reading the manifests, the build machines, S3 and this machine's library…").size(13.0).color(theme::text()));
                });
                return;
            }
        };
        let stale = self.asked.as_ref().is_some_and(|(s, _)| *s != self.set);

        egui::ScrollArea::vertical().id_salt("pipeline").auto_shrink([false, false]).show(ui, |ui| {
            self.set_row(ui, &f);
            ui.add_space(8.0);
            let Some(set) = f.sets.iter().find(|s| s.set == self.set).cloned() else {
                ui.label(RichText::new("Pick an environment set.").size(13.0).color(theme::text()));
                return;
            };
            if stale {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new(format!("Reading {}…", self.set)).size(13.0).color(theme::text()));
                });
                return;
            }
            stage_strip(ui, &set);
            ui.add_space(12.0);
            let lang = set.language.clone();
            let builds: HashMap<String, Vec<PkgBuild>> = match cat {
                Some(c) => f.rows.iter().map(|r| (r.name.to_lowercase(), c.builds_of(&r.name, &lang).into_iter().filter(|b| b.set.is_empty() || b.set == set.set).collect())).collect(),
                None => HashMap::new(),
            };
            let now_building = cat.map(|c| c.building_now(&lang, &set.set)).unwrap_or_default();
            building_now(ui, &now_building);
            let subs = self.submissions(&set.set);
            let mut cells: Vec<(String, Stage)> = f.rows.iter().map(|r| (r.name.clone(), stage_of(r, builds.get(&r.name.to_lowercase()).map_or(&[][..], |v| v.as_slice())))).collect();
            for (n, _, _) in &subs {
                if !f.rows.iter().any(|r| r.name.eq_ignore_ascii_case(n)) {
                    cells.push((n.clone(), Stage::Submitted));
                }
            }
            self.submit_row(ui, ctx, backend, &set);
            ui.add_space(10.0);
            self.map(ui, &cells);
            if let Some(p) = self.pick.clone() {
                ui.add_space(12.0);
                let row = f.rows.iter().find(|r| r.name.eq_ignore_ascii_case(&p)).cloned();
                let b = builds.get(&p.to_lowercase()).cloned().unwrap_or_default();
                let sub = subs.iter().find(|(n, _, _)| n.eq_ignore_ascii_case(&p)).map(|(_, v, r)| (v.clone(), r.clone()));
                journey(ui, &f, &set, &p, row.as_ref(), &b, sub.as_ref());
            }
        });
    }

    fn set_row(&mut self, ui: &mut egui::Ui, f: &PackageFlow) {
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("Environment").size(13.0).strong().color(theme::text_strong()));
            let mut sets: Vec<&PfSet> = f.sets.iter().filter(|s| s.records > 0).collect();
            sets.sort_by(|a, b| a.language.cmp(&b.language).then(b.set.cmp(&a.set)));
            for s in sets {
                let worst = s.stages.iter().map(|st| state_rank(&st.state)).max().unwrap_or(0);
                let on = s.set == self.set;
                let text = RichText::new(&s.set).size(12.5).color(if on { theme::text_strong() } else { theme::text() });
                let r = ui.add(egui::Button::selectable(on, text).min_size(egui::vec2(0.0, 26.0)).stroke(egui::Stroke::new(1.0, rank_color(worst))));
                if r.on_hover_text(format!("{} records · {}", s.records, rank_word(worst))).clicked() && !on {
                    self.set = s.set.clone();
                    self.pick = None;
                    self.only = None;
                }
            }
        });
    }

    fn submit_row(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, set: &PfSet) {
        ui.horizontal_wrapped(|ui| {
            if ui.add(egui::Button::new(RichText::new(if self.submit_open { "Cancel" } else { "+ Submit a package for build" }).size(13.0)).min_size(egui::vec2(0.0, 28.0))).clicked() {
                self.submit_open = !self.submit_open;
            }
            if let Some(r) = &*self.sent.lock().unwrap() {
                match r {
                    Ok(m) => ui.label(RichText::new(m).size(13.0).color(theme::ok())),
                    Err(e) => ui.label(RichText::new(e).size(13.0).color(theme::alt())),
                };
            }
        });
        if !self.submit_open {
            return;
        }
        egui::Frame::new().fill(theme::surface()).stroke(egui::Stroke::new(1.0, theme::pane_brd())).corner_radius(8).inner_margin(12).show(ui, |ui| {
            ui.label(RichText::new(format!("Build a {} package into {}", set.language, set.set)).size(14.0).strong().color(theme::text_strong()));
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.add(egui::TextEdit::singleline(&mut self.sub_name).hint_text("package name").desired_width(220.0));
                ui.add(egui::TextEdit::singleline(&mut self.sub_version).hint_text("version (blank: newest)").desired_width(170.0));
            });
            ui.add(egui::TextEdit::multiline(&mut self.sub_why).hint_text("what it is for - the ndexr team reads this").desired_rows(2).desired_width(f32::INFINITY));
            let name = self.sub_name.trim().to_owned();
            let ok = !name.is_empty() && !name.contains(char::is_whitespace);
            if ui.add_enabled(ok, theme::primary_button("Submit")).clicked() {
                let what = submission_words(&name, &self.sub_version, &set.set);
                let trying = if self.sub_why.trim().is_empty() { format!("add {name} to {} and build it", set.set) } else { self.sub_why.trim().to_owned() };
                let (slot, c) = (self.sent.clone(), ctx.clone());
                *slot.lock().unwrap() = None;
                let shown = name.clone();
                backend.query(Query::SendRequest { domain: "ndexr.ndexr.io".into(), what, trying, blocked: false, files: vec![] }, ctx, move |r: Result<serde_json::Value, String>| {
                    *slot.lock().unwrap() = Some(r.map(|id| format!("{shown} submitted - request #{id}; it shows here as it moves")));
                    c.request_repaint();
                });
                self.submit_open = false;
                self.sub_name.clear();
                self.sub_version.clear();
                self.sub_why.clear();
                // Ask for the requests again soon, so the cell appears.
                self.requests_at = f64::NEG_INFINITY;
                self.pick = Some(name);
            }
        });
    }

    /// Every package as a cell, coloured by its stage; a legend of counts
    /// that filters; a search box. A click opens its journey.
    fn map(&mut self, ui: &mut egui::Ui, cells: &[(String, Stage)]) {
        let mut counts: BTreeMap<Stage, usize> = BTreeMap::new();
        for (_, s) in cells {
            *counts.entry(*s).or_default() += 1;
        }
        ui.horizontal_wrapped(|ui| {
            for st in Stage::ALL {
                let n = counts.get(&st).copied().unwrap_or(0);
                if n == 0 && st != Stage::Planned {
                    continue;
                }
                let on = self.only == Some(st);
                let label = format!("      {n} {}", st.word());
                let t = if on { RichText::new(label).font(theme::display(13.0)).color(theme::text_strong()) } else { RichText::new(label).size(13.0).color(theme::text()) };
                let r = ui.add(egui::Button::selectable(on, t).min_size(egui::vec2(0.0, 26.0)));
                let cell = egui::Rect::from_center_size(egui::pos2(r.rect.left() + 15.0, r.rect.center().y), egui::vec2(14.0, 14.0));
                paint_cell(ui.painter(), cell, st);
                if on {
                    theme::selected_bar(ui.painter(), r.rect);
                }
                if r.on_hover_text("show only these; again for all").clicked() {
                    self.only = if on { None } else { Some(st) };
                }
            }
            ui.add(egui::TextEdit::singleline(&mut self.find).hint_text("find a package").desired_width(180.0));
        });
        ui.add_space(6.0);
        let q = self.find.trim().to_lowercase();
        let mut shown: Vec<&(String, Stage)> = cells.iter().filter(|(n, s)| self.only.is_none_or(|o| o == *s) && (q.is_empty() || n.to_lowercase().contains(&q))).collect();
        shown.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
        let size = if shown.len() > 400 { 14.0 } else { 18.0 };
        let per = ((ui.available_width() + 3.0) / (size + 3.0)).floor().max(1.0) as usize;
        let rows = shown.len().div_ceil(per);
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), rows as f32 * (size + 3.0)), egui::Sense::click());
        let p = ui.painter_at(rect);
        let hover = resp.hover_pos();
        let mut over: Option<usize> = None;
        for (i, (name, st)) in shown.iter().enumerate() {
            let x = rect.left() + (i % per) as f32 * (size + 3.0);
            let y = rect.top() + (i / per) as f32 * (size + 3.0);
            let r = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(size, size));
            let picked = self.pick.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(name));
            paint_cell(&p, r, *st);
            if picked {
                p.rect_stroke(r.expand(1.5), 3.0, egui::Stroke::new(2.0, theme::text_strong()), egui::StrokeKind::Outside);
            }
            if hover.is_some_and(|h| r.contains(h)) {
                over = Some(i);
            }
        }
        if let Some(i) = over {
            let (n, st) = shown[i];
            resp.clone().on_hover_text(format!("{n} · {}", st.word()));
            if resp.clicked() {
                self.pick = Some(n.clone());
            }
        }
        if shown.is_empty() {
            ui.label(RichText::new("No package matches.").size(13.0).color(theme::text()));
        }
    }
}

fn state_rank(s: &str) -> u8 {
    match s {
        "ok" => 0,
        "behind" | "stale" | "partial" | "waiting" => 1,
        "missing" | "failed" | "error" | "none" => 2,
        _ => 1,
    }
}

fn rank_color(r: u8) -> Color32 {
    match r {
        0 => theme::ok(),
        1 => theme::amber(),
        _ => theme::alt(),
    }
}

fn rank_word(r: u8) -> &'static str {
    match r {
        0 => "every stage up to date",
        1 => "a stage is behind",
        _ => "a stage is missing",
    }
}

fn stage_title(key: &str) -> &str {
    match key {
        "planned" => "Planned",
        "built" => "Built",
        "published" => "Published",
        "synced" => "Synced",
        "installed" => "Installed here",
        "cvmfs" => "On CVMFS",
        k => k,
    }
}

/// The set's stages as tiles, left to right, ops-style: the number, where
/// and when, and the fix when one is behind.
fn stage_strip(ui: &mut egui::Ui, set: &PfSet) {
    // Each arrow takes about 26 points with its spacing.
    let n = set.stages.len().max(1) as f32;
    let w = ((ui.available_width() - (n - 1.0) * 26.0) / n).max(150.0);
    ui.horizontal_wrapped(|ui| {
        for (i, st) in set.stages.iter().enumerate() {
            if i > 0 {
                ui.label(RichText::new("→").size(18.0).color(theme::text()));
            }
            stage_tile(ui, st, w);
        }
    });
}

fn stage_tile(ui: &mut egui::Ui, st: &PfStage, w: f32) {
    let c = rank_color(state_rank(&st.state));
    egui::Frame::new().fill(c.gamma_multiply(0.10)).stroke(egui::Stroke::new(1.5, c)).corner_radius(10).inner_margin(10).show(ui, |ui| {
        ui.set_width(w - 24.0);
        // Stacked: in the strip's wrapping row the tile's parts ran sideways.
        ui.vertical(|ui| stage_body(ui, st, c));
    });
}

fn stage_body(ui: &mut egui::Ui, st: &PfStage, c: Color32) {
    {
        ui.label(RichText::new(stage_title(&st.key)).size(13.0).strong().color(theme::text_strong()));
        ui.label(RichText::new(&st.value).size(24.0).strong().color(c));
        if !st.note.is_empty() {
            ui.add(egui::Label::new(RichText::new(&st.note).size(12.5).color(theme::text())).wrap());
        }
        if !st.fix.is_empty() {
            ui.add(egui::Label::new(RichText::new(&st.fix).monospace().size(12.0).color(theme::text_strong())).wrap());
            if ui.small_button("copy").on_hover_text("copy the command that fixes it").clicked() {
                ui.ctx().copy_text(st.fix.clone());
            }
        }
    }
}

fn building_now(ui: &mut egui::Ui, now: &[(String, PkgBuild)]) {
    if now.is_empty() {
        return;
    }
    egui::Frame::new().fill(theme::amber().gamma_multiply(0.10)).corner_radius(8).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(RichText::new(format!("Building now · {}", now.len())).size(14.0).strong().color(theme::amber()));
        for (name, b) in now.iter().take(12) {
            ui.label(RichText::new(format!("{name} on {} ({}) since {}", b.machine, b.arch, stamp(b.started))).size(13.0).color(theme::text_strong()));
        }
    });
    ui.add_space(8.0);
}

fn dur(s: i64) -> String {
    if s < 60 { format!("{s} s") } else if s < 3600 { format!("{} min {:02} s", s / 60, s % 60) } else { format!("{} h {:02} min", s / 3600, (s % 3600) / 60) }
}

/// One package's way from asked-for to loaded: a node per stage, each with
/// where it is and when.
#[allow(clippy::too_many_arguments)]
fn journey(ui: &mut egui::Ui, f: &PackageFlow, set: &PfSet, name: &str, row: Option<&PfRow>, builds: &[PkgBuild], sub: Option<&(String, RequestView)>) {
    let stage = row.map_or(Stage::Submitted, |r| stage_of(r, builds));
    egui::Frame::new().fill(theme::surface()).stroke(egui::Stroke::new(1.0, theme::pane_brd())).corner_radius(10).inner_margin(12).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new(name).size(20.0).strong().color(theme::text_strong()));
            ui.label(RichText::new(format!("■ {}", stage.word())).size(15.0).color(stage.color()));
            ui.label(RichText::new(format!("in {}", set.set)).size(14.0).color(theme::text()));
        });
        ui.add_space(8.0);
        let w = ((ui.available_width() - 4.0 * 30.0) / 5.0).max(170.0);
        let reached = |s: Stage| stage >= s && stage != Stage::Failed || (stage == Stage::Failed && s <= Stage::Planned);
        ui.horizontal_wrapped(|ui| {
            // 1. Asked for.
            let mut lines = Vec::new();
            if let Some((v, r)) = sub {
                lines.push(format!("request #{} · {} · {}", r.id, r.status, r.created));
                if !v.is_empty() {
                    lines.push(format!("version {v} asked"));
                }
            }
            match row {
                Some(r) if !r.requested.is_empty() => lines.push(format!("in the manifest at {} ({})", r.requested, if r.source.is_empty() { "source not named" } else { &r.source })),
                Some(_) => {
                    let by = f.trace.as_ref().filter(|t| t.name.eq_ignore_ascii_case(name)).map(|t| t.needed_by.join(", ")).unwrap_or_default();
                    lines.push(if by.is_empty() { "a dependency of a manifest package".into() } else { format!("a dependency of {by}") });
                }
                None => lines.push("not in the manifest yet: the team adds it, then it builds".into()),
            }
            node(ui, w, "Asked for", lines, row.is_some() || sub.is_some(), Stage::Planned.color());
            arrow(ui);
            // 2. Built.
            let mut lines = Vec::new();
            let mut seen_arch = std::collections::BTreeSet::new();
            for b in builds {
                if !seen_arch.insert(b.arch.clone()) {
                    continue;
                }
                let what = match b.status {
                    b'r' => format!("building on {} ({}) since {}", b.machine, b.arch, stamp(b.started)),
                    b'f' => format!("failed on {} ({}) {} after {}", b.machine, b.arch, stamp(b.started), dur(b.secs)),
                    b's' => format!("stopped on {} ({}) {}", b.machine, b.arch, stamp(b.started)),
                    _ => format!("on {} ({}) {} in {}", b.machine, b.arch, stamp(b.started), dur(b.secs)),
                };
                lines.push(what);
            }
            if lines.is_empty() {
                lines.push(if set.built.host.is_empty() { "no build recorded for it".into() } else { format!("with the set on {} · {}", set.built.host, set.built.at) });
            }
            let built_color = if stage == Stage::Failed { Stage::Failed.color() } else if stage == Stage::Building { Stage::Building.color() } else { Stage::Built.color() };
            node(ui, w, "Built", lines, reached(Stage::Building) || stage == Stage::Failed, built_color);
            arrow(ui);
            // 3. Published.
            let mut lines = Vec::new();
            if let Some(r) = row.filter(|r| !r.published.is_empty()) {
                lines.push(format!("{} in the public repo", r.published));
                if !r.file.is_empty() {
                    lines.push(format!("{}/{}/{}/{}", f.repo, f.triple, set.set, r.file));
                }
                if r.size > 0 {
                    lines.push(format!("{:.1} MB · sha256 {}", r.size as f64 / 1e6, r.sha256.get(..12).unwrap_or(&r.sha256)));
                }
                for p in &set.published {
                    lines.push(format!("{}: {}", p.triple, if p.found { format!("published {} by {}", p.published_at, p.host) } else { "not published".into() }));
                }
            } else {
                lines.push("not in the public repo yet".into());
            }
            node(ui, w, "Published", lines, reached(Stage::Published), Stage::Published.color());
            arrow(ui);
            // 4. On this machine.
            let mut lines = Vec::new();
            match row.filter(|r| !r.local.is_empty()) {
                Some(r) => {
                    lines.push(format!("{} installed", r.local));
                    lines.push(set.library.clone());
                    if !r.synced.is_empty() && r.synced != r.local {
                        lines.push(format!("the last sync has {}", r.synced));
                    }
                }
                None => lines.push(if row.is_some_and(|r| !r.published.is_empty()) { format!("not installed here: ndexr pkgs sync {}", set.set) } else { "not installed here".into() }),
            }
            node(ui, w, "On this machine", lines, reached(Stage::Here), Stage::Here.color());
            arrow(ui);
            // 5. Loaded.
            let lines = vec![
                format!("ml {}", set.module),
                if set.module_on_stack { "the module is on CVMFS".into() } else { "the module is not on this machine's CVMFS".into() },
                set.load.clone(),
            ];
            node(ui, w, "Loaded by", lines, reached(Stage::Here) && set.module_on_stack, theme::ok());
        });
        if let Some(t) = f.trace.as_ref().filter(|t| t.name.eq_ignore_ascii_case(name)) {
            ui.add_space(8.0);
            if !t.deps.is_empty() {
                let missing: Vec<&str> = t.deps.iter().filter(|(_, v)| v.is_empty()).map(|(n, _)| n.as_str()).collect();
                ui.label(RichText::new(format!("Needs {}: {}", t.deps.len(), t.deps.iter().map(|(n, v)| if v.is_empty() { format!("{n} (not in the set)") } else { format!("{n} {v}") }).collect::<Vec<_>>().join(", "))).size(13.0).color(theme::text()));
                if !missing.is_empty() {
                    ui.label(RichText::new(format!("Not in the set: {}", missing.join(", "))).size(13.0).color(theme::amber()));
                }
            }
            if !t.toolchain.is_empty() {
                ui.label(RichText::new(format!("Built with {}", t.toolchain.join(" · "))).size(13.0).color(theme::text()));
            }
        }
        if let Some((_, r)) = sub {
            ui.add_space(6.0);
            ui.label(RichText::new(format!("Its thread is request #{} in Messages.", r.id)).size(13.0).color(theme::text()));
        }
    });
}

fn arrow(ui: &mut egui::Ui) {
    ui.label(RichText::new("→").size(20.0).color(theme::text()));
}

fn node(ui: &mut egui::Ui, w: f32, title: &str, lines: Vec<String>, reached: bool, c: Color32) {
    let c = if reached { c } else { Color32::from_rgb(120, 128, 140) };
    egui::Frame::new().fill(c.gamma_multiply(if reached { 0.12 } else { 0.05 })).stroke(egui::Stroke::new(if reached { 2.0 } else { 1.0 }, c)).corner_radius(10).inner_margin(10).show(ui, |ui| {
        ui.set_width(w - 24.0);
        ui.vertical(|ui| node_body(ui, title, &lines, reached, c));
    });
}

fn node_body(ui: &mut egui::Ui, title: &str, lines: &[String], reached: bool, c: Color32) {
    {
        ui.horizontal(|ui| {
            ui.label(RichText::new(if reached { "●" } else { "○" }).size(14.0).color(c));
            ui.label(RichText::new(title).size(14.0).strong().color(theme::text_strong()));
        });
        for l in lines.iter().filter(|l| !l.is_empty()) {
            ui.add(egui::Label::new(RichText::new(l).size(12.5).color(theme::text())).wrap());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(requested: &str, published: &str, local: &str) -> PfRow {
        PfRow { name: "x".into(), requested: requested.into(), published: published.into(), local: local.into(), ..Default::default() }
    }

    fn b(status: u8, started: i64) -> PkgBuild {
        PkgBuild { status, machine: "intel".into(), arch: "x86_64".into(), set: String::new(), started, secs: 5 }
    }

    #[test]
    fn a_package_is_as_far_as_its_furthest_record() {
        assert_eq!(stage_of(&row("1.0", "", ""), &[]), Stage::Planned);
        assert_eq!(stage_of(&row("1.0", "", ""), &[b(b'f', 2), b(b'd', 1)]), Stage::Failed, "the newest build failed");
        assert_eq!(stage_of(&row("1.0", "", ""), &[b(b'd', 2), b(b'f', 1)]), Stage::Built);
        assert_eq!(stage_of(&row("1.0", "1.0", ""), &[b(b'd', 2)]), Stage::Published);
        assert_eq!(stage_of(&row("1.0", "1.0", "1.0"), &[b(b'f', 3)]), Stage::Here, "installed here outranks a later failure");
        assert_eq!(stage_of(&row("1.0", "1.0", "1.0"), &[b(b'r', 4)]), Stage::Building, "a rebuild running shows");
    }

    #[test]
    fn a_submission_reads_back() {
        let w = submission_words("tfrmt", "0.3.0", "R/4.6.1-bioc3.24");
        assert_eq!(w, "Build package: tfrmt 0.3.0 into R/4.6.1-bioc3.24");
        assert_eq!(parse_submission(&w), Some(("tfrmt".into(), "0.3.0".into(), "R/4.6.1-bioc3.24".into())));
        assert_eq!(parse_submission(&submission_words("polars", "", "Python/3.13.15")), Some(("polars".into(), String::new(), "Python/3.13.15".into())));
        assert_eq!(parse_submission("something else"), None);
    }
}

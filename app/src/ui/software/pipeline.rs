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
    /// Every package as a square, asked for (else only what needs attention).
    show_all: bool,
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
                    ui.add(crate::ui::kit::spinner::Spinner::new());
                    ui.label(RichText::new("Reading the manifests, the build machines, S3 and this machine's library…").size(13.0).color(theme::text()));
                });
                return;
            }
        };
        let stale = self.asked.as_ref().is_some_and(|(s, _)| *s != self.set);

        egui::ScrollArea::vertical().id_salt("pipeline").auto_shrink([false, false]).show(ui, |ui| {
            ui.add_space(6.0);
            self.set_row(ui, &f);
            ui.add_space(8.0);
            let Some(set) = f.sets.iter().find(|s| s.set == self.set).cloned() else {
                ui.label(RichText::new("Pick an environment set.").size(13.0).color(theme::text()));
                return;
            };
            if stale {
                ui.horizontal(|ui| {
                    ui.add(crate::ui::kit::spinner::Spinner::new());
                    ui.label(RichText::new(format!("Reading {}…", self.set)).size(13.0).color(theme::text()));
                });
                return;
            }
            let lang = set.language.clone();
            let builds: HashMap<String, Vec<PkgBuild>> = match cat {
                Some(c) => f.rows.iter().map(|r| (r.name.to_lowercase(), c.builds_of(&r.name, &lang).into_iter().filter(|b| b.set.is_empty() || b.set == set.set).collect())).collect(),
                None => HashMap::new(),
            };
            let subs = self.submissions(&set.set);
            // Records never built on purpose: `Source: base` comes with R itself,
            // `windows-only` cannot build on Linux. They were "not built yet"
            // (stats, RDCOMClient in R/4.6.1-bioc3.23, 2026-11-29).
            let by_design = |r: &PfRow| matches!(r.source.as_str(), "base" | "windows-only");
            let skipped: Vec<String> = f.rows.iter().filter(|r| by_design(r)).map(|r| format!("{} ({})", r.name, if r.source == "base" { "comes with R" } else { "Windows only" })).collect();
            let mut cells: Vec<(String, Stage)> = f.rows.iter().filter(|r| !by_design(r)).map(|r| (r.name.clone(), stage_of(r, builds.get(&r.name.to_lowercase()).map_or(&[][..], |v| v.as_slice())))).collect();
            for (n, _, _) in &subs {
                if !f.rows.iter().any(|r| r.name.eq_ignore_ascii_case(n)) {
                    cells.push((n.clone(), Stage::Submitted));
                }
            }
            let mut counts: BTreeMap<Stage, usize> = BTreeMap::new();
            for (_, st) in &cells {
                *counts.entry(*st).or_default() += 1;
            }
            set_header(ui, &set, &counts, cells.len());
            ui.add_space(14.0);
            stage_track(ui, &set);
            fixes(ui, &set);
            ui.add_space(16.0);
            let now_building = cat.map(|c| c.building_now(&lang, &set.set)).unwrap_or_default();
            building_now(ui, &now_building);
            section(ui, "Packages", &format!("{} in {}", cells.len(), set.set));
            self.progress_bar(ui, &counts, cells.len());
            ui.add_space(10.0);
            self.attention(ui, &cells);
            if !skipped.is_empty() {
                ui.add_space(4.0);
                ui.label(RichText::new(format!("Not built here, on purpose: {}", skipped.join(", "))).size(13.0).color(theme::text()));
            }
            ui.add_space(10.0);
            self.submit_row(ui, ctx, backend, &set);
            ui.add_space(10.0);
            self.map(ui, &cells, &counts);
            if let Some(p) = self.pick.clone() {
                ui.add_space(12.0);
                let row = f.rows.iter().find(|r| r.name.eq_ignore_ascii_case(&p)).cloned();
                let b = builds.get(&p.to_lowercase()).cloned().unwrap_or_default();
                let sub = subs.iter().find(|(n, _, _)| n.eq_ignore_ascii_case(&p)).map(|(_, v, r)| (v.clone(), r.clone()));
                journey(ui, &f, &set, &p, row.as_ref(), &b, sub.as_ref());
            }
        });
    }

    /// The sets, grouped by language: each a button showing its version; the
    /// one shown bold with a bar (theme::selected_bar), a "!" on one whose
    /// stages are not all up to date - a mark, not only a border colour.
    fn set_row(&mut self, ui: &mut egui::Ui, f: &PackageFlow) {
        let mut sets: Vec<&PfSet> = f.sets.iter().filter(|s| s.records > 0).collect();
        sets.sort_by(|a, b| a.language.cmp(&b.language).then(b.set.cmp(&a.set)));
        let mut langs: Vec<&str> = sets.iter().map(|s| s.language.as_str()).collect();
        langs.dedup();
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (li, lang) in langs.iter().enumerate() {
                if li > 0 {
                    ui.add_space(10.0);
                }
                // As tall as the buttons beside it, so it sits on their line.
                let w = ui.fonts_mut(|f| f.layout_no_wrap((*lang).to_owned(), theme::display(13.0), theme::text_strong()).size().x);
                ui.add_sized([w, 28.0], egui::Label::new(RichText::new(*lang).font(theme::display(13.0)).color(theme::text_strong())));
                for s in sets.iter().filter(|s| s.language == *lang) {
                    let worst = s.stages.iter().map(|st| state_rank(&st.state)).max().unwrap_or(0);
                    let on = s.set == self.set;
                    let short = s.set.split_once('/').map_or(s.set.as_str(), |(_, v)| v);
                    let word = if worst > 0 { format!("{short} !") } else { short.to_owned() };
                    let t = if on { RichText::new(word).font(theme::display(13.0)).color(theme::text_strong()) } else { RichText::new(word).size(13.0).color(theme::text()) };
                    let r = ui.add(egui::Button::selectable(on, t).min_size(egui::vec2(0.0, 28.0)));
                    if on {
                        theme::selected_bar(ui.painter(), r.rect);
                    }
                    if r.on_hover_text(format!("{} · {} records · {}", s.set, s.records, rank_word(worst))).clicked() && !on {
                        self.set = s.set.clone();
                        self.pick = None;
                        self.only = None;
                        self.show_all = false;
                    }
                }
            }
        });
    }

    /// Every package as one bar, a segment per stage in order, its count
    /// written in it where it fits. A click on a segment shows only those.
    fn progress_bar(&mut self, ui: &mut egui::Ui, counts: &BTreeMap<Stage, usize>, total: usize) {
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 34.0), egui::Sense::click());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 8.0, theme::surface());
        if total == 0 {
            return;
        }
        let mut x = rect.left();
        let order = [Stage::Here, Stage::Published, Stage::Built, Stage::Building, Stage::Failed, Stage::Planned, Stage::Submitted];
        let hover = resp.hover_pos();
        for st in order {
            let n = counts.get(&st).copied().unwrap_or(0);
            if n == 0 {
                continue;
            }
            let w = (rect.width() * n as f32 / total as f32).max(3.0);
            let seg = egui::Rect::from_min_max(egui::pos2(x, rect.top()), egui::pos2((x + w).min(rect.right()), rect.bottom()));
            p.rect_filled(seg.shrink2(egui::vec2(1.0, 0.0)), 6.0, st.color());
            let label = format!("{n} {}", st.word());
            let ink = if theme::is_light() { Color32::WHITE } else { Color32::from_rgb(12, 14, 18) };
            let g = p.layout_no_wrap(label.clone(), theme::display(13.0), ink);
            if g.size().x + 16.0 < seg.width() {
                p.galley(seg.center() - g.size() / 2.0, g, ink);
            } else if n.to_string().len() as f32 * 9.0 + 8.0 < seg.width() {
                let g = p.layout_no_wrap(n.to_string(), theme::display(13.0), ink);
                p.galley(seg.center() - g.size() / 2.0, g, ink);
            }
            if hover.is_some_and(|h| seg.contains(h)) {
                resp.clone().on_hover_text(format!("{label} - click to list them"));
                if resp.clicked() {
                    self.only = if self.only == Some(st) { None } else { Some(st) };
                }
            }
            x += w;
        }
    }

    /// What is not on this machine yet, by name, worst first: the packages a
    /// person came to find. All there: one line that says so.
    fn attention(&mut self, ui: &mut egui::Ui, cells: &[(String, Stage)]) {
        let mut todo: Vec<&(String, Stage)> = cells.iter().filter(|(_, s)| *s != Stage::Here).collect();
        todo.sort_by_key(|(n, s)| (match s {
            Stage::Failed => 0,
            Stage::Building => 1,
            Stage::Submitted => 2,
            Stage::Planned => 3,
            Stage::Built => 4,
            _ => 5,
        }, n.to_lowercase()));
        if todo.is_empty() {
            ui.horizontal(|ui| {
                ui.label(RichText::new("✓").size(18.0).color(theme::ok()));
                ui.label(RichText::new(format!("All {} packages are on this machine.", cells.len())).size(14.0).color(theme::text_strong()));
            });
            return;
        }
        ui.label(RichText::new(format!("Not on this machine yet · {}", todo.len())).font(theme::display(14.0)).color(theme::text_strong()));
        ui.add_space(4.0);
        // A line per stage, its name written out (not only the cell's shape
        // and colour), then its packages.
        let mut shown = 0;
        let mut i = 0;
        while i < todo.len() && shown < 120 {
            let st = todo[i].1;
            let group: Vec<&&(String, Stage)> = todo[i..].iter().take_while(|(_, s)| *s == st).collect();
            i += group.len();
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                let (cell, _) = ui.allocate_exact_size(egui::vec2(14.0, 14.0), egui::Sense::hover());
                paint_cell(ui.painter(), cell, st);
                ui.label(RichText::new(format!("{} · {}", st.word(), group.len())).font(theme::display(13.5)).color(theme::text_strong()));
                for (n, _) in group.iter().take(120 - shown) {
                    let on = self.pick.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(n));
                    let t = if on { RichText::new(n).font(theme::display(13.0)).color(theme::text_strong()) } else { RichText::new(n).size(13.0).color(theme::text_strong()) };
                    let r = ui.add(egui::Button::selectable(on, t).min_size(egui::vec2(0.0, 26.0)));
                    if on {
                        theme::selected_bar(ui.painter(), r.rect);
                    }
                    if r.on_hover_text(format!("{n} · {} - its journey", st.word())).clicked() {
                        self.pick = Some(n.clone());
                    }
                }
            });
            shown += group.len();
        }
        if todo.len() > 120 {
            ui.label(RichText::new(format!("and {} more - list a stage below to see them all", todo.len() - 120)).size(13.0).color(theme::text()));
        }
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

    /// Every package as a cell (paint_cell), on demand: a filter, a search,
    /// or "Show all". A click opens its journey.
    fn map(&mut self, ui: &mut egui::Ui, cells: &[(String, Stage)], counts: &BTreeMap<Stage, usize>) {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for st in Stage::ALL {
                let n = counts.get(&st).copied().unwrap_or(0);
                if n == 0 {
                    continue;
                }
                let on = self.only == Some(st);
                let label = format!("      {n} {}", st.word());
                let t = if on { RichText::new(label).font(theme::display(13.0)).color(theme::text_strong()) } else { RichText::new(label).size(13.0).color(theme::text()) };
                let r = ui.add(egui::Button::selectable(on, t).min_size(egui::vec2(0.0, 28.0)));
                paint_cell(ui.painter(), egui::Rect::from_center_size(egui::pos2(r.rect.left() + 15.0, r.rect.center().y), egui::vec2(14.0, 14.0)), st);
                if on {
                    theme::selected_bar(ui.painter(), r.rect);
                }
                if r.on_hover_text("list only these; again for all").clicked() {
                    self.only = if on { None } else { Some(st) };
                }
            }
            ui.add(egui::TextEdit::singleline(&mut self.find).hint_text("find a package").desired_width(200.0));
            if self.only.is_none() && self.find.trim().is_empty() {
                let w = if self.show_all { "Hide the squares" } else { "Show every package as a square" };
                if ui.add(egui::Button::new(RichText::new(w).size(13.0)).min_size(egui::vec2(0.0, 28.0))).clicked() {
                    self.show_all = !self.show_all;
                }
            }
        });
        let q = self.find.trim().to_lowercase();
        if self.only.is_none() && q.is_empty() && !self.show_all {
            return;
        }
        ui.add_space(8.0);
        let mut shown: Vec<&(String, Stage)> = cells.iter().filter(|(n, s)| self.only.is_none_or(|o| o == *s) && (q.is_empty() || n.to_lowercase().contains(&q))).collect();
        shown.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
        if shown.is_empty() {
            ui.label(RichText::new("No package matches.").size(13.0).color(theme::text()));
            return;
        }
        // Few enough to read: their names, each with its cell.
        if shown.len() <= 150 {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                for (n, st) in &shown {
                    let on = self.pick.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(n));
                    let r = ui.add(egui::Button::selectable(on, RichText::new(format!("      {n}")).size(13.0).color(theme::text_strong())).min_size(egui::vec2(0.0, 26.0)));
                    paint_cell(ui.painter(), egui::Rect::from_center_size(egui::pos2(r.rect.left() + 14.0, r.rect.center().y), egui::vec2(13.0, 13.0)), *st);
                    if on {
                        theme::selected_bar(ui.painter(), r.rect);
                    }
                    if r.on_hover_text(st.word()).clicked() {
                        self.pick = Some(n.clone());
                    }
                }
            });
            return;
        }
        let size = 16.0;
        let per = ((ui.available_width() + 4.0) / (size + 4.0)).floor().max(1.0) as usize;
        let rows = shown.len().div_ceil(per);
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), rows as f32 * (size + 4.0)), egui::Sense::click());
        let p = ui.painter_at(rect);
        let hover = resp.hover_pos();
        let mut over: Option<usize> = None;
        for (i, (name, st)) in shown.iter().enumerate() {
            let x = rect.left() + (i % per) as f32 * (size + 4.0);
            let y = rect.top() + (i / per) as f32 * (size + 4.0);
            let r = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(size, size));
            paint_cell(&p, r, *st);
            if self.pick.as_deref().is_some_and(|p| p.eq_ignore_ascii_case(name)) {
                p.rect_stroke(r.expand(2.0), 3.0, egui::Stroke::new(2.0, theme::text_strong()), egui::StrokeKind::Outside);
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

/// A heading over a part of the page: a word, and what it holds.
fn section(ui: &mut egui::Ui, title: &str, what: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(title).font(theme::display(17.0)).color(theme::text_strong()));
        ui.label(RichText::new(what).size(13.5).color(theme::text()));
    });
    ui.add_space(6.0);
}

/// The set in one line: its name, large, and where its packages are.
fn set_header(ui: &mut egui::Ui, set: &PfSet, counts: &BTreeMap<Stage, usize>, total: usize) {
    let n = |s: Stage| counts.get(&s).copied().unwrap_or(0);
    ui.add_space(6.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        ui.label(RichText::new(&set.set).font(theme::display(24.0)).color(theme::text_strong()));
        for (v, w) in [(total, "packages"), (n(Stage::Here), "on this machine"), (n(Stage::Here) + n(Stage::Published), "published"), (n(Stage::Failed), "failed"), (n(Stage::Building), "building")] {
            if v == 0 && (w == "failed" || w == "building") {
                continue;
            }
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 5.0;
                ui.label(RichText::new(v.to_string()).font(theme::display(20.0)).color(theme::text_strong()));
                ui.label(RichText::new(w).size(13.5).color(theme::text()));
            });
        }
    });
}

/// The set's stages as one track, ops-style: a node per stage on a line,
/// its title, its number large, and one line of where and when (the whole
/// of it on hover). A node's state is its shape as well as its colour: ✓ up
/// to date, ! behind, ✕ missing.
fn stage_track(ui: &mut egui::Ui, set: &PfSet) {
    let n = set.stages.len();
    if n == 0 {
        return;
    }
    let (rect, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 120.0), egui::Sense::hover());
    let p = ui.painter_at(rect);
    let col = rect.width() / n as f32;
    let y = rect.top() + 18.0;
    let rad = 13.0;
    for i in 0..n.saturating_sub(1) {
        let x0 = rect.left() + col * (i as f32 + 0.5) + rad + 4.0;
        let x1 = rect.left() + col * (i as f32 + 1.5) - rad - 4.0;
        p.line_segment([egui::pos2(x0, y), egui::pos2(x1, y)], egui::Stroke::new(3.0, theme::moss()));
    }
    let ink = if theme::is_light() { Color32::WHITE } else { Color32::from_rgb(12, 14, 18) };
    for (i, st) in set.stages.iter().enumerate() {
        let cx = rect.left() + col * (i as f32 + 0.5);
        let rank = state_rank(&st.state);
        let c = rank_color(rank);
        let center = egui::pos2(cx, y);
        p.circle_filled(center, rad, c);
        let k = 5.0;
        match rank {
            0 => {
                p.line_segment([center + egui::vec2(-k, 0.0), center + egui::vec2(-1.5, k - 1.0)], egui::Stroke::new(2.5, ink));
                p.line_segment([center + egui::vec2(-1.5, k - 1.0), center + egui::vec2(k + 1.0, -k + 0.5)], egui::Stroke::new(2.5, ink));
            }
            1 => {
                p.line_segment([center + egui::vec2(0.0, -k - 1.0), center + egui::vec2(0.0, 2.0)], egui::Stroke::new(2.5, ink));
                p.circle_filled(center + egui::vec2(0.0, k), 1.6, ink);
            }
            _ => {
                p.line_segment([center + egui::vec2(-k, -k), center + egui::vec2(k, k)], egui::Stroke::new(2.5, ink));
                p.line_segment([center + egui::vec2(-k, k), center + egui::vec2(k, -k)], egui::Stroke::new(2.5, ink));
            }
        }
        let room = col - 16.0;
        let centered = |text: &str, font: egui::FontId, color: Color32, top: f32| {
            let mut job = egui::text::LayoutJob::single_section(text.to_owned(), egui::TextFormat { font_id: font, color, ..Default::default() });
            job.wrap = egui::text::TextWrapping::truncate_at_width(room);
            let g = p.layout_job(job);
            p.galley(egui::pos2(cx - g.size().x / 2.0, top), g, color);
        };
        let state = match rank {
            0 => "ok",
            1 => "behind",
            _ => "missing",
        };
        centered(&format!("{} · {state}", stage_title(&st.key)), theme::display(13.5), theme::text_strong(), y + rad + 8.0);
        centered(&st.value, theme::display(26.0), c, y + rad + 28.0);
        centered(if st.face.is_empty() { &st.note } else { &st.face }, egui::FontId::proportional(12.5), theme::text(), y + rad + 64.0);
        let cell = egui::Rect::from_center_size(egui::pos2(cx, rect.center().y), egui::vec2(col, rect.height()));
        let tip = if st.fix.is_empty() { format!("{}: {}\n{}", stage_title(&st.key), st.value, st.note) } else { format!("{}: {}\n{}\nfix: {}", stage_title(&st.key), st.value, st.note, st.fix) };
        ui.interact(cell, ui.id().with(("stage", i)), egui::Sense::hover()).on_hover_text(tip);
    }
}

/// The stages that are behind, each with the command that brings it up to
/// date, in full and copyable - not squeezed into the track.
fn fixes(ui: &mut egui::Ui, set: &PfSet) {
    let todo: Vec<&PfStage> = set.stages.iter().filter(|s| !s.fix.is_empty()).collect();
    if todo.is_empty() {
        return;
    }
    ui.add_space(8.0);
    egui::Frame::new().fill(theme::amber().gamma_multiply(0.10)).stroke(egui::Stroke::new(1.0, theme::amber())).corner_radius(8).inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
        ui.set_width(ui.available_width());
        for st in todo {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new("!").font(theme::display(15.0)).color(theme::amber()));
                ui.label(RichText::new(format!("{} is behind:", stage_title(&st.key))).size(13.5).color(theme::text_strong()));
                // Whole or on the next line, never broken inside a version
                // ("Python/3.13. / 15", dream #959).
                ui.add(egui::Label::new(RichText::new(&st.fix).monospace().size(13.0).color(theme::text_strong())).extend());
                if ui.small_button("copy").on_hover_text("copy the command").clicked() {
                    ui.ctx().copy_text(st.fix.clone());
                }
            });
        }
    });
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
        let reached = |s: Stage| stage >= s && stage != Stage::Failed || (stage == Stage::Failed && s <= Stage::Planned);
        // Five equal columns, numbered in order: nothing wraps sideways.
        let mut nodes: Vec<(&str, Vec<String>, bool, Color32)> = Vec::new();
        {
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
            // Planned's grey reads as "not reached" on every other node.
            nodes.push(("Asked for", lines, row.is_some() || sub.is_some(), Stage::Submitted.color()));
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
            nodes.push(("Built", lines, reached(Stage::Building) || stage == Stage::Failed, built_color));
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
            nodes.push(("Published", lines, reached(Stage::Published), Stage::Published.color()));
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
            nodes.push(("On this machine", lines, reached(Stage::Here), Stage::Here.color()));
            // 5. Loaded.
            let lines = vec![
                format!("ml {}", set.module),
                if set.module_on_stack { "the module is on CVMFS".into() } else { "the module is not on this machine's CVMFS".into() },
                set.load.clone(),
            ];
            nodes.push(("Loaded by", lines, reached(Stage::Here) && set.module_on_stack, theme::ok()));
        }
        ui.columns(nodes.len(), |cols| {
            for (i, (title, lines, reached, c)) in nodes.into_iter().enumerate() {
                node(&mut cols[i], i + 1, title, lines, reached, c);
            }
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

/// One stage of a package's journey, in its column: its number and title,
/// ● reached or ○ not (a shape, not only a colour), and its lines.
fn node(ui: &mut egui::Ui, n: usize, title: &str, lines: Vec<String>, reached: bool, c: Color32) {
    let c = if reached { c } else { Color32::from_rgb(120, 128, 140) };
    egui::Frame::new().fill(c.gamma_multiply(if reached { 0.12 } else { 0.04 })).stroke(egui::Stroke::new(if reached { 2.0 } else { 1.0 }, c)).corner_radius(10).inner_margin(10).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_min_height(150.0);
        ui.horizontal(|ui| {
            ui.label(RichText::new(if reached { "●" } else { "○" }).size(15.0).color(c));
            ui.label(RichText::new(format!("{n} · {title}")).font(theme::display(14.0)).color(theme::text_strong()));
        });
        ui.add_space(4.0);
        for l in lines.iter().filter(|l| !l.is_empty()) {
            ui.add(egui::Label::new(RichText::new(l).size(12.5).color(theme::text())).wrap());
        }
    });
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

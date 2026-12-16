//! The Tree tab: the whole project's structure at once, beside Files and
//! Editor (operator, 2026-12-15: "need to be able to see tree of files in
//! files as well ... something like tree or structure ... a tab which gives
//! us that upper level display as well so we can meta program over files and
//! folders"). Files is one folder at a time; this is every folder, opened and
//! closed in place, with what each holds.
//!
//! To work over many files at once: tick rows (a folder stands for
//! everything in it), then hand them to the agent, copy their paths, or copy
//! them as a tree. A file's click opens it in Editor; a folder's opens or
//! closes it; the right-click menu is Files' own (explorer.rs). The walk is
//! host/tree.rs, one answer for the whole project.

use std::collections::{BTreeSet, HashSet};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use super::{explorer, human_bytes, Ide, Tab};
use crate::api::{Query, TreeEntry, TreeView};
use crate::ui::kit::theme;

/// Asked again this often while the tab is drawn: a project's folders
/// change under agents and terminals.
const EVERY: f64 = 15.0;
const ROW_H: f32 = 24.0;
const INDENT: f32 = 16.0;

#[derive(Default)]
pub struct TreePane {
    got: Arc<Mutex<Option<Result<TreeView, String>>>>,
    /// The folder and the Hidden choice last asked for, and when.
    asked: Option<(String, bool, f64)>,
    busy: Arc<std::sync::atomic::AtomicBool>,
    /// Folders open, by path from the root. Opened at depth 0 on first look.
    open: HashSet<String>,
    opened_root: String,
    /// The top folders were opened for this project's first look.
    seeded: bool,
    /// Rows ticked, by path from the root.
    picked: BTreeSet<String>,
    filter: String,
    all: bool,
    said: Option<(f64, String)>,
}

/// What a row or a button asked for, done after the drawing.
enum Do {
    Toggle(String),
    Open(String),
    Pick(String, bool),
    OpenAll(bool),
    Ask(Vec<String>),
    Copy(String, String),
    Explore(explorer::Act),
}

/// `path` is under `dir` (or is it).
fn under(path: &str, dir: &str) -> bool {
    path == dir || path.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))
}

/// The rows drawn: with no filter, every entry whose folders are all open;
/// with one, every entry whose path holds it (any case) and the folders on
/// the way to it.
pub(crate) fn visible<'a>(entries: &'a [TreeEntry], open: &HashSet<String>, filter: &str) -> Vec<&'a TreeEntry> {
    let f = filter.trim().to_lowercase();
    if f.is_empty() {
        let mut out = Vec::new();
        // The folder a closed one hides everything under.
        let mut closed: Option<&str> = None;
        for e in entries {
            if let Some(c) = closed {
                if under(&e.path, c) {
                    continue;
                }
                closed = None;
            }
            out.push(e);
            if e.dir && !open.contains(&e.path) {
                closed = Some(&e.path);
            }
        }
        return out;
    }
    let hits: Vec<&str> = entries.iter().filter(|e| e.path.to_lowercase().contains(&f)).map(|e| e.path.as_str()).collect();
    entries.iter().filter(|e| hits.iter().any(|h| *h == e.path || (e.dir && under(h, &e.path)))).collect()
}

/// The picked rows as paths, a folder standing for itself (its contents go
/// with it): no path inside another picked one.
pub(crate) fn tops(picked: &BTreeSet<String>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for p in picked {
        if !out.iter().any(|o| under(p, o)) {
            out.push(p.clone());
        }
    }
    out
}

/// The entries (all of them, or the picked ones and everything inside) as a
/// plain indented tree, folders ending in `/`: to paste into a chat or a doc.
pub(crate) fn as_text(root_name: &str, entries: &[TreeEntry], picked: &[String]) -> String {
    let mut s = format!("{root_name}/\n");
    for e in entries {
        if !picked.is_empty() && !picked.iter().any(|p| under(&e.path, p) || (e.dir && under(p, &e.path))) {
            continue;
        }
        let name = e.path.rsplit('/').next().unwrap_or(&e.path);
        s.push_str(&"  ".repeat(usize::from(e.depth) + 1));
        s.push_str(name);
        if e.dir {
            s.push('/');
        }
        s.push('\n');
    }
    s
}

/// What the agent is handed for the picked paths.
pub(crate) fn ask_text(paths: &[String], entries: &[TreeEntry]) -> String {
    let mut s = String::from("About these in the project:\n");
    for p in paths {
        match entries.iter().find(|e| &e.path == p) {
            Some(e) if e.dir => s.push_str(&format!("- {p}/ (folder, {} files)\n", e.files)),
            _ => s.push_str(&format!("- {p}\n")),
        }
    }
    s
}

impl Ide {
    /// The Tree tab.
    pub(crate) fn structure_tab(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        let root = self.domain.as_ref().map(|d| d.path.clone()).unwrap_or_else(|| self.files_path.clone());
        let now = ctx.input(|i| i.time);
        let t = &mut self.structure;
        let stale = match &t.asked {
            Some((r, a, at)) => *r != root || *a != t.all || now - at > EVERY,
            None => true,
        };
        if stale && !root.is_empty() && !t.busy.load(std::sync::atomic::Ordering::Relaxed) {
            t.asked = Some((root.clone(), t.all, now));
            t.busy.store(true, std::sync::atomic::Ordering::Relaxed);
            let (slot, busy) = (t.got.clone(), t.busy.clone());
            self.backend.query(Query::Tree { path: root.clone(), all: t.all }, ctx, move |r: Result<TreeView, String>| {
                *slot.lock().unwrap() = Some(r);
                busy.store(false, std::sync::atomic::Ordering::Relaxed);
            });
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(EVERY));
        let got = t.got.lock().unwrap().clone();
        // Another project: start it as Files does, its top folders shut.
        if t.opened_root != root {
            t.opened_root = root.clone();
            t.open.clear();
            t.picked.clear();
            t.seeded = false;
        }
        let mut todo: Vec<Do> = Vec::new();
        let words = ui.available_width() > 420.0;

        theme::strip(ui, theme::TOOL_H, theme::bg(), |ui| {
            use crate::ui::kit::icons::{tool, Glyph};
            ui.add_space(4.0);
            if tool(ui, Glyph::Refresh, None, "read the project's tree again").clicked() {
                t.asked = None;
            }
            if ui.checkbox(&mut t.all, "Hidden").on_hover_text("show dotfiles and what .gitignore leaves out (.git stays hidden)").changed() {
                t.asked = None;
            }
            ui.add(egui::TextEdit::singleline(&mut t.filter).hint_text("Filter by name or path").desired_width(if words { 200.0 } else { 110.0 }));
            if words {
                if ui.button("Open all").on_hover_text("open every folder").clicked() {
                    todo.push(Do::OpenAll(true));
                }
                if ui.button("Close all").clicked() {
                    todo.push(Do::OpenAll(false));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(4.0);
                if let Some(Ok(v)) = &got {
                    if ui.button(if words { "Copy tree" } else { "Copy" }).on_hover_text("the whole tree as indented text, to paste into a chat or a document").clicked() {
                        let name = root.rsplit('/').next().unwrap_or(&root).to_owned();
                        todo.push(Do::Copy(as_text(&name, &v.entries, &[]), "Copied the tree".into()));
                    }
                }
                if t.busy.load(std::sync::atomic::Ordering::Relaxed) {
                    ui.spinner();
                }
            });
        });

        let v = match &got {
            None => {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(RichText::new("Reading the project's tree").color(theme::text()));
                });
                return;
            }
            Some(Err(e)) => {
                ui.add_space(12.0);
                ui.label(RichText::new(e).color(theme::text_strong()));
                return;
            }
            Some(Ok(v)) => v,
        };
        if !t.seeded && !v.entries.is_empty() {
            // First look: the top folders open, one level down.
            t.seeded = true;
            t.open.extend(v.entries.iter().filter(|e| e.dir && e.depth == 0).map(|e| e.path.clone()));
        }

        let folders = v.entries.iter().filter(|e| e.dir).count();
        egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(root.rsplit('/').next().unwrap_or(&root)).monospace().size(12.0).strong().color(theme::text_strong()));
                ui.label(RichText::new(format!("{folders} folders · {} files · {}", v.files, human_bytes(v.bytes))).size(12.5).color(theme::text()));
                if v.cut {
                    ui.label(RichText::new(format!("first {} shown - the project has more", v.entries.len())).size(12.5).strong().color(theme::text_strong()));
                }
            });
        });

        // The picked rows and what can be done with them.
        let tops = tops(&t.picked);
        if !tops.is_empty() {
            egui::Frame::new().fill(theme::primary().gamma_multiply(0.12)).inner_margin(egui::Margin::symmetric(8, 5)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new(format!("✓ {} picked", tops.len())).strong().color(theme::text_strong()));
                    if ui.add(theme::primary_button("Ask the agent")).on_hover_text("put these paths in the agent's message box, to say what to do with them").clicked() {
                        todo.push(Do::Ask(tops.clone()));
                    }
                    if ui.button("Copy paths").clicked() {
                        todo.push(Do::Copy(tops.join("\n"), format!("Copied {} paths", tops.len())));
                    }
                    if ui.button("Copy as tree").clicked() {
                        let name = root.rsplit('/').next().unwrap_or(&root).to_owned();
                        todo.push(Do::Copy(as_text(&name, &v.entries, &tops), "Copied the picked part of the tree".into()));
                    }
                    if ui.button("Clear").clicked() {
                        for p in &tops {
                            todo.push(Do::Pick(p.clone(), false));
                        }
                    }
                });
            });
        }
        if let Some((at, said)) = &t.said {
            if now - at < 5.0 {
                ui.label(RichText::new(said).size(12.5).strong().color(theme::text_strong()));
            }
        }

        let rows = visible(&v.entries, &t.open, &t.filter);
        let filtering = !t.filter.trim().is_empty();
        let open_paths: HashSet<&str> = self.docs.iter().map(|d| d.path.as_str()).collect();
        let base = v.root.trim_end_matches('/').to_owned();
        egui::ScrollArea::both().auto_shrink([false, false]).show_rows(ui, ROW_H, rows.len(), |ui, range| {
            for i in range {
                let e = rows[i];
                let full = format!("{base}/{}", e.path);
                let (r, resp) = super::table_row(ui, i, ROW_H);
                let x0 = r.left() + 6.0 + f32::from(e.depth) * INDENT;
                // Guides down the indent, one per level: where a row sits.
                for d in 0..e.depth {
                    let x = r.left() + 6.0 + f32::from(d) * INDENT + 7.0;
                    ui.painter().vline(x, r.y_range(), egui::Stroke::new(1.0, theme::moss().gamma_multiply(0.6)));
                }
                // The tick: a box, filled with a tick when picked - shape, not hue.
                let picked = t.picked.contains(&e.path) || t.picked.iter().any(|p| under(&e.path, p));
                let tick = egui::Rect::from_center_size(egui::pos2(x0 + 7.0, r.center().y), egui::vec2(13.0, 13.0));
                let tr = ui.interact(tick.expand(3.0), resp.id.with("tick"), egui::Sense::click());
                ui.painter().rect_stroke(tick, 2.0, egui::Stroke::new(1.2, if tr.hovered() { theme::text_strong() } else { theme::text() }), egui::StrokeKind::Inside);
                if picked {
                    ui.painter().text(tick.center(), egui::Align2::CENTER_CENTER, "✓", egui::FontId::proportional(12.0), theme::text_strong());
                }
                if tr.on_hover_text(if picked { "unpick" } else { "pick - a folder picks everything in it" }).clicked() {
                    todo.push(Do::Pick(e.path.clone(), !picked));
                }
                let mut x = x0 + 20.0;
                if e.dir {
                    let shut = !filtering && !t.open.contains(&e.path);
                    let arrow = if e.link { "↪" } else if shut { "▸" } else { "▾" };
                    ui.painter().text(egui::pos2(x + 5.0, r.center().y), egui::Align2::CENTER_CENTER, arrow, egui::FontId::proportional(12.0), theme::text_strong());
                }
                x += 14.0;
                let (g, c) = super::file_glyph(&e.path, e.dir);
                crate::ui::kit::icons::paint(ui.painter(), egui::Rect::from_center_size(egui::pos2(x + 7.0, r.center().y), egui::vec2(14.0, 14.0)), g, c);
                x += 20.0;
                let name = e.path.rsplit('/').next().unwrap_or(&e.path);
                let what = if e.dir {
                    if e.link {
                        "linked folder".to_owned()
                    } else {
                        format!("{} files · {}", e.files, human_bytes(e.bytes))
                    }
                } else {
                    human_bytes(e.bytes)
                };
                let wg = ui.painter().layout_no_wrap(what, egui::FontId::monospace(11.0), theme::text());
                let right = r.right() - 8.0;
                let name_w = (right - wg.size().x - 12.0 - x).max(40.0);
                let mut text = RichText::new(name).monospace().size(12.0);
                text = if e.dir { text.strong().color(theme::text_strong()) } else { text.color(theme::text()) };
                if open_paths.contains(full.as_str()) {
                    // Open in Editor: underlined, a mark that is not a colour.
                    text = text.underline();
                }
                super::cell(ui, r, x - r.left(), name_w, text, false);
                if right - wg.size().x > x + 40.0 {
                    ui.painter().galley(egui::pos2(right - wg.size().x, r.center().y - wg.size().y / 2.0), wg, theme::text());
                }
                resp.context_menu(|ui| {
                    if e.dir {
                        if ui.button(if t.open.contains(&e.path) { "Close" } else { "Open" }).clicked() {
                            todo.push(Do::Toggle(e.path.clone()));
                        }
                    } else if ui.button("Open").clicked() {
                        todo.push(Do::Open(full.clone()));
                    }
                    if ui.button(if picked { "Unpick" } else { "Pick" }).clicked() {
                        todo.push(Do::Pick(e.path.clone(), !picked));
                    }
                    if ui.button("Ask the agent about this").clicked() {
                        todo.push(Do::Ask(vec![e.path.clone()]));
                    }
                    ui.separator();
                    let mut acts = Vec::new();
                    explorer::row_menu(ui, &full, e.dir, &mut acts);
                    todo.extend(acts.into_iter().map(Do::Explore));
                });
                if resp.on_hover_text(&full).clicked() {
                    todo.push(if e.dir { Do::Toggle(e.path.clone()) } else { Do::Open(full.clone()) });
                }
            }
            if rows.is_empty() {
                ui.label(RichText::new(if filtering { "Nothing matches the filter" } else { "An empty folder" }).color(theme::text()));
            }
        });

        let entries = v.entries.clone();
        for d in todo {
            let t = &mut self.structure;
            match d {
                Do::Toggle(p) => {
                    if !t.open.remove(&p) {
                        t.open.insert(p);
                    }
                }
                Do::OpenAll(on) => {
                    t.open.clear();
                    if on {
                        t.open.extend(entries.iter().filter(|e| e.dir).map(|e| e.path.clone()));
                    }
                }
                Do::Pick(p, on) => {
                    if on {
                        t.picked.insert(p);
                    } else {
                        // Unpicking a row inside a picked folder unpicks the folder.
                        t.picked.retain(|x| !under(&p, x) && !under(x, &p));
                    }
                }
                Do::Copy(text, said) => {
                    ctx.copy_text(text);
                    t.said = Some((now, said));
                }
                Do::Ask(paths) => {
                    self.agent.add_to_input(&ask_text(&paths, &entries));
                    self.bring(Tab::Agents);
                }
                Do::Open(full) => {
                    self.open(full, ctx);
                    self.bring(Tab::Editor);
                }
                Do::Explore(a) => {
                    self.explorer_act(a, ctx);
                    self.structure.asked = None;
                }
            }
        }
        self.explorer_poll(ctx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(path: &str, dir: bool) -> TreeEntry {
        TreeEntry { path: path.into(), dir, depth: path.matches('/').count() as u16, ..Default::default() }
    }

    fn tree() -> Vec<TreeEntry> {
        vec![e("src", true), e("src/app", true), e("src/app/main.rs", false), e("src/lib.rs", false), e("README.md", false)]
    }

    fn paths(v: Vec<&TreeEntry>) -> Vec<&str> {
        v.into_iter().map(|e| e.path.as_str()).collect()
    }

    #[test]
    fn a_shut_folder_hides_what_is_under_it_and_a_filter_shows_the_way_to_a_match() {
        let t = tree();
        assert_eq!(paths(visible(&t, &HashSet::new(), "")), ["src", "README.md"]);
        let open: HashSet<String> = ["src".to_owned()].into();
        assert_eq!(paths(visible(&t, &open, "")), ["src", "src/app", "src/lib.rs", "README.md"]);
        assert_eq!(paths(visible(&t, &HashSet::new(), "MAIN")), ["src", "src/app", "src/app/main.rs"]);
    }

    #[test]
    fn a_picked_folder_stands_for_what_is_in_it() {
        let picked: BTreeSet<String> = ["src".to_owned(), "src/lib.rs".to_owned(), "README.md".to_owned()].into();
        assert_eq!(tops(&picked), ["README.md", "src"]);
        let t = tree();
        assert_eq!(as_text("p", &t, &["src/app".to_owned()]), "p/\n  src/\n    app/\n      main.rs\n");
        assert_eq!(as_text("p", &t, &[]).lines().count(), 6);
        let a = ask_text(&["src/app".to_owned(), "README.md".to_owned()], &t);
        assert!(a.contains("- src/app/ (folder, 0 files)") && a.contains("- README.md"), "{a}");
    }
}

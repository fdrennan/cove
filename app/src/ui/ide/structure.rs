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
//!
//! A source file opens further (2026-12-21: "tree should expand down into
//! function calls in the files for supported languages"): into the
//! functions it defines, each function into the calls it makes, and a call
//! to a function in the same file into that function's calls. Any of those
//! rows opens Editor at its line. The reading is project/outline.rs, over
//! the file's text from ReadFile, so no host change and no language server.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use super::{explorer, human_bytes, Ide, Tab};
use crate::api::{FileText, Query, TreeEntry, TreeView};
use crate::project::outline::{self, Kind, Outline};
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
    /// Folders the walk left unread, read when opened: by path from the
    /// root. Asked again with the root's refresh.
    deep: Arc<Mutex<HashMap<String, TreeView>>>,
    /// Reads asked for and not answered yet.
    reading: Arc<Mutex<HashSet<String>>>,
    /// A path to open down to and scroll to (Files' Show in Tree).
    reveal: Option<String>,
    /// The folder Files was showing when Tree last followed it.
    followed: String,
    /// Each opened source file's functions and calls, by path from the
    /// root, with the file's modified time they were read at.
    outlines: Arc<Mutex<HashMap<String, (i64, Arc<Result<Outline, String>>)>>>,
    /// Files being read for that.
    outlining: Arc<Mutex<HashSet<String>>>,
}

/// Reads of unread folders in flight at once: Open all on a huge project
/// must not ask for thousands.
const READS: usize = 4;

impl TreePane {
    /// Open down to `full` (an absolute path) and scroll to it.
    pub(crate) fn reveal(&mut self, full: &str) {
        self.reveal = Some(full.trim_end_matches('/').to_owned());
        self.filter.clear();
    }
}

/// The walk's entries with each unread folder that has been read since put
/// in place: its contents under it, its counts its own.
pub(crate) fn spliced(entries: &[TreeEntry], deep: &HashMap<String, TreeView>) -> Vec<TreeEntry> {
    let mut out = Vec::with_capacity(entries.len());
    splice_into(entries, "", 0, deep, &mut out);
    out
}

fn splice_into(entries: &[TreeEntry], prefix: &str, depth: u16, deep: &HashMap<String, TreeView>, out: &mut Vec<TreeEntry>) {
    for e in entries {
        let mut e = e.clone();
        e.path = format!("{prefix}{}", e.path);
        e.depth += depth;
        match deep.get(&e.path).filter(|_| e.unread) {
            Some(sub) => {
                e.unread = false;
                e.partial = sub.cut;
                e.files = sub.files;
                e.bytes = sub.bytes;
                let (p, d) = (format!("{}/", e.path), e.depth + 1);
                out.push(e);
                splice_into(&sub.entries, &p, d, deep, out);
            }
            None => out.push(e),
        }
    }
}

/// The folders on the way to `rel` (not `rel` itself), top first.
fn ancestors(rel: &str) -> Vec<String> {
    let parts: Vec<&str> = rel.split('/').collect();
    (1..parts.len()).map(|n| parts[..n].join("/")).collect()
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
    /// A file at a line: a function or a call in it.
    OpenAt(String, usize),
}

/// A row under a source file: a function it defines, a call one makes, or
/// a note (reading, nothing found) with no line.
pub(crate) struct Sym {
    /// Its key in `open`: the file's path, then each step down.
    key: String,
    file: String,
    depth: u16,
    name: String,
    what: String,
    line: usize,
    /// A shape that says what it is, never a colour: ƒ a function, ◆ a
    /// class or impl, ↳ a call.
    mark: &'static str,
    /// It has rows under it.
    opens: bool,
    /// A call's function, when this file defines it: its line.
    def_line: Option<usize>,
}

pub(crate) enum Row<'a> {
    Entry(&'a TreeEntry),
    Sym(Sym),
}

fn note(file: &TreeEntry, text: impl Into<String>) -> Row<'static> {
    Row::Sym(Sym { key: String::new(), file: file.path.clone(), depth: file.depth + 1, name: text.into(), what: String::new(), line: 0, mark: "·", opens: false, def_line: None })
}

/// The rows under `scope` (None: the file itself): its definitions, then
/// its calls, each open one followed by its own. `seen` holds the
/// definitions already open above, so a call back up the chain (a
/// recursion) does not open again.
pub(crate) fn sym_rows(o: &Outline, file: &str, scope: Option<usize>, key: &str, depth: u16, seen: &mut Vec<usize>, open: &HashSet<String>, out: &mut Vec<Row>) {
    for (i, d) in o.children(scope) {
        let k = format!("{key}\u{1f}d{i}");
        let opens = o.has_children(Some(i));
        let span = if d.end > d.line { format!("lines {}-{}", d.line, d.end) } else { format!("line {}", d.line) };
        let mark = if d.kind == Kind::Holder { "◆" } else { "ƒ" };
        out.push(Row::Sym(Sym { key: k.clone(), file: file.to_owned(), depth, name: d.name.clone(), what: span, line: d.line, mark, opens, def_line: None }));
        if opens && open.contains(&k) && !seen.contains(&i) {
            seen.push(i);
            sym_rows(o, file, Some(i), &k, depth + 1, seen, open, out);
            seen.pop();
        }
    }
    for c in o.calls_of(scope) {
        let k = format!("{key}\u{1f}c{}", c.name);
        let callee = o.callee(&c.name);
        let opens = callee.filter(|j| Some(*j) != scope && !seen.contains(j) && o.has_children(Some(*j)));
        let times = if c.count > 1 { format!("called {}× · first", c.count) } else { "called".to_owned() };
        let what = format!("{times} line {}", c.line);
        out.push(Row::Sym(Sym { key: k.clone(), file: file.to_owned(), depth, name: format!("{}()", c.name), what, line: c.line, mark: "↳", opens: opens.is_some(), def_line: callee.map(|j| o.defs[j].line) }));
        if let Some(j) = opens.filter(|_| open.contains(&k)) {
            seen.push(j);
            sym_rows(o, file, Some(j), &k, depth + 1, seen, open, out);
            seen.pop();
        }
    }
}

/// Draw one row under a file.
fn sym_row(ui: &mut egui::Ui, i: usize, s: &Sym, base: &str, open: &HashSet<String>, todo: &mut Vec<Do>) {
    let (r, resp) = super::table_row(ui, i, ROW_H);
    for d in 0..s.depth {
        let x = r.left() + 6.0 + f32::from(d) * INDENT + 7.0;
        ui.painter().vline(x, r.y_range(), egui::Stroke::new(1.0, theme::moss().gamma_multiply(0.6)));
    }
    let mut x = r.left() + 6.0 + f32::from(s.depth) * INDENT + 20.0;
    if s.opens {
        let shut = !open.contains(&s.key);
        let ar = egui::Rect::from_center_size(egui::pos2(x + 5.0, r.center().y), egui::vec2(16.0, ROW_H));
        let a = ui.interact(ar, resp.id.with("open"), egui::Sense::click());
        ui.painter().text(ar.center(), egui::Align2::CENTER_CENTER, if shut { "▸" } else { "▾" }, egui::FontId::proportional(12.0), theme::text_strong());
        if a.on_hover_text(if shut { "show what it calls" } else { "hide what it calls" }).clicked() {
            todo.push(Do::Toggle(s.key.clone()));
        }
    }
    x += 14.0;
    ui.painter().text(egui::pos2(x + 7.0, r.center().y), egui::Align2::CENTER_CENTER, s.mark, egui::FontId::proportional(13.0), theme::text_strong());
    x += 20.0;
    let wg = ui.painter().layout_no_wrap(s.what.clone(), egui::FontId::monospace(11.0), theme::text());
    let right = r.right() - 8.0;
    let name_w = (right - wg.size().x - 12.0 - x).max(40.0);
    let mut text = RichText::new(&s.name).monospace().size(12.0).color(theme::text());
    if s.mark != "↳" && s.line > 0 {
        text = text.strong().color(theme::text_strong());
    }
    super::cell(ui, r, x - r.left(), name_w, text, false);
    if right - wg.size().x > x + 40.0 {
        ui.painter().galley(egui::pos2(right - wg.size().x, r.center().y - wg.size().y / 2.0), wg, theme::text());
    }
    if s.line == 0 {
        return;
    }
    let full = format!("{base}/{}", s.file);
    resp.context_menu(|ui| {
        if ui.button(format!("Open at line {}", s.line)).clicked() {
            todo.push(Do::OpenAt(full.clone(), s.line));
        }
        if let Some(l) = s.def_line {
            if ui.button(format!("Go to its definition, line {l}")).clicked() {
                todo.push(Do::OpenAt(full.clone(), l));
            }
        }
        if s.opens && ui.button(if open.contains(&s.key) { "Hide what it calls" } else { "Show what it calls" }).clicked() {
            todo.push(Do::Toggle(s.key.clone()));
        }
        if ui.button("Copy name").clicked() {
            todo.push(Do::Copy(s.name.trim_end_matches("()").to_owned(), format!("Copied {}", s.name)));
        }
    });
    if resp.on_hover_text(format!("{}:{}", s.file, s.line)).clicked() {
        todo.push(Do::OpenAt(full, s.line));
    }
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

/// Read one folder the walk left unread (`rel` from `root`), into `deep`.
fn read_folder(backend: &crate::backend::Backend, t: &TreePane, root: &str, rel: &str, ctx: &egui::Context) {
    t.reading.lock().unwrap().insert(rel.to_owned());
    let (deep, reading, key) = (t.deep.clone(), t.reading.clone(), rel.to_owned());
    let path = format!("{}/{rel}", root.trim_end_matches('/'));
    backend.query(Query::Tree { path, all: t.all }, ctx, move |r: Result<TreeView, String>| {
        if let Ok(v) = r {
            deep.lock().unwrap().insert(key.clone(), v);
        }
        reading.lock().unwrap().remove(&key);
    });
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
            // The folders read since are read again with it.
            let again: Vec<String> = t.deep.lock().unwrap().keys().cloned().collect();
            for rel in again {
                read_folder(&self.backend, t, &root, &rel, ctx);
            }
        }
        ctx.request_repaint_after(std::time::Duration::from_secs_f64(EVERY));
        let got = t.got.lock().unwrap().clone();
        // Another project: start it as Files does, its top folders shut.
        if t.opened_root != root {
            t.opened_root = root.clone();
            t.open.clear();
            t.picked.clear();
            t.seeded = false;
            t.deep.lock().unwrap().clear();
            t.followed.clear();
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
                t.deep.lock().unwrap().clear();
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
                    ui.add(crate::ui::kit::spinner::Spinner::new());
                }
            });
        });

        let v = match &got {
            None => {
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.add(crate::ui::kit::spinner::Spinner::new());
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

        let merged = spliced(&v.entries, &t.deep.lock().unwrap());
        let base = v.root.trim_end_matches('/').to_owned();
        let rel_of = |full: &str| full.trim_end_matches('/').strip_prefix(&format!("{base}/")).map(str::to_owned);
        // Follow Files: the folder it shows is opened down to and marked.
        let in_files = rel_of(&self.files_path);
        let mut scroll_to: Option<String> = None;
        if self.files_path != t.followed {
            t.followed = self.files_path.clone();
            if let Some(rel) = &in_files {
                t.open.extend(ancestors(rel));
                scroll_to = Some(rel.clone());
            }
        }
        if let Some(full) = t.reveal.take() {
            if let Some(rel) = rel_of(&full) {
                t.open.extend(ancestors(&rel));
                if merged.iter().any(|e| e.dir && e.path == rel) {
                    t.open.insert(rel.clone());
                }
                scroll_to = Some(rel);
            }
        }
        // Open folders the walk had no room for are read now, a few at a time.
        let want: Vec<String> = merged.iter().filter(|e| e.unread && t.open.contains(&e.path)).map(|e| e.path.clone()).collect();
        for rel in want {
            let n = t.reading.lock().unwrap().len();
            if n >= READS {
                break;
            }
            if !t.reading.lock().unwrap().contains(&rel) {
                read_folder(&self.backend, t, &root, &rel, ctx);
            }
        }
        let v = &TreeView { entries: merged, root: v.root.clone(), bytes: v.bytes, files: v.files, cut: v.cut };
        let folders = v.entries.iter().filter(|e| e.dir).count();
        egui::Frame::new().inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(RichText::new(root.rsplit('/').next().unwrap_or(&root)).monospace().size(12.0).strong().color(theme::text_strong()));
                ui.label(RichText::new(format!("{folders} folders · {} files · {}", v.files, human_bytes(v.bytes))).size(12.5).color(theme::text()));
                let unread = v.entries.iter().filter(|e| e.unread).count();
                if unread > 0 {
                    ui.label(RichText::new(format!("{unread} folders not read yet - open one to read it")).size(12.5).strong().color(theme::text_strong()));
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

        // The tree's rows, and under each opened source file its functions.
        let mut rows: Vec<Row> = Vec::new();
        let mut want: Vec<(String, i64)> = Vec::new();
        {
            let outlines = t.outlines.lock().unwrap();
            for e in visible(&v.entries, &t.open, &t.filter) {
                rows.push(Row::Entry(e));
                if e.dir || !t.open.contains(&e.path) || outline::lang_of(&e.path).is_none() {
                    continue;
                }
                match outlines.get(&e.path) {
                    Some((stamp, o)) => {
                        if *stamp != e.modified {
                            want.push((e.path.clone(), e.modified));
                        }
                        match &**o {
                            Ok(o) => {
                                let n = rows.len();
                                sym_rows(o, &e.path, None, &e.path, e.depth + 1, &mut Vec::new(), &t.open, &mut rows);
                                if rows.len() == n {
                                    rows.push(note(e, "no functions or calls found"));
                                }
                            }
                            Err(err) => rows.push(note(e, err.clone())),
                        }
                    }
                    None => {
                        want.push((e.path.clone(), e.modified));
                        rows.push(note(e, "reading its functions…"));
                    }
                }
            }
        }
        for (rel, stamp) in want {
            if !t.outlining.lock().unwrap().insert(rel.clone()) {
                continue;
            }
            let Some(lang) = outline::lang_of(&rel) else { continue };
            let (slot, busy, key) = (t.outlines.clone(), t.outlining.clone(), rel.clone());
            self.backend.query(Query::ReadFile { path: format!("{base}/{rel}") }, ctx, move |r: Result<FileText, String>| {
                let o = r.map(|f| outline::outline(&f.text, lang));
                slot.lock().unwrap().insert(key.clone(), (stamp, Arc::new(o)));
                busy.lock().unwrap().remove(&key);
            });
        }
        let filtering = !t.filter.trim().is_empty();
        let open_paths: HashSet<&str> = self.docs.iter().map(|d| d.path.as_str()).collect();
        let mut area = egui::ScrollArea::both().auto_shrink([false, false]);
        if let Some(i) = scroll_to.and_then(|rel| rows.iter().position(|r| matches!(r, Row::Entry(e) if e.path == rel))) {
            area = area.vertical_scroll_offset((i as f32 - 3.0).max(0.0) * ROW_H);
        }
        let reading = t.reading.lock().unwrap().clone();
        area.show_rows(ui, ROW_H, rows.len(), |ui, range| {
            for i in range {
                let e = match &rows[i] {
                    Row::Entry(e) => *e,
                    Row::Sym(s) => {
                        sym_row(ui, i, s, &base, &t.open, &mut todo);
                        continue;
                    }
                };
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
                } else if outline::lang_of(&e.path).is_some() {
                    // A source file opens into its functions; its row still opens it.
                    let shut = !t.open.contains(&e.path);
                    let ar = egui::Rect::from_center_size(egui::pos2(x + 5.0, r.center().y), egui::vec2(16.0, ROW_H));
                    let a = ui.interact(ar, resp.id.with("open"), egui::Sense::click());
                    ui.painter().text(ar.center(), egui::Align2::CENTER_CENTER, if shut { "▸" } else { "▾" }, egui::FontId::proportional(12.0), theme::text_strong());
                    if a.on_hover_text(if shut { "show its functions and what they call" } else { "hide its functions" }).clicked() {
                        todo.push(Do::Toggle(e.path.clone()));
                    }
                }
                x += 14.0;
                let (g, c) = super::file_glyph(&e.path, e.dir);
                crate::ui::kit::icons::paint(ui.painter(), egui::Rect::from_center_size(egui::pos2(x + 7.0, r.center().y), egui::vec2(14.0, 14.0)), g, c);
                x += 20.0;
                let name = e.path.rsplit('/').next().unwrap_or(&e.path);
                let mut what = if e.dir {
                    if e.link {
                        "linked folder".to_owned()
                    } else if e.unread {
                        if reading.contains(&e.path) { "reading…".to_owned() } else { "not read yet - open to read".to_owned() }
                    } else {
                        // At least this much when part of it was not read.
                        format!("{}{} files · {}", if e.partial { "≥ " } else { "" }, e.files, human_bytes(e.bytes))
                    }
                } else {
                    human_bytes(e.bytes)
                };
                if in_files.as_deref() == Some(e.path.as_str()) {
                    // The folder Files is showing: said in words, not a colour.
                    what = format!("◂ in Files · {what}");
                }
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
                    } else {
                        if ui.button("Open").clicked() {
                            todo.push(Do::Open(full.clone()));
                        }
                        if outline::lang_of(&e.path).is_some() && ui.button(if t.open.contains(&e.path) { "Hide its functions" } else { "Show its functions" }).clicked() {
                            todo.push(Do::Toggle(e.path.clone()));
                        }
                    }
                    if ui.button(if picked { "Unpick" } else { "Pick" }).clicked() {
                        todo.push(Do::Pick(e.path.clone(), !picked));
                    }
                    if ui.button("Ask the agent about this").clicked() {
                        todo.push(Do::Ask(vec![e.path.clone()]));
                    }
                    if ui.button("Show in Files").clicked() {
                        let dir = if e.dir { full.clone() } else { full.rsplit_once('/').map_or(base.clone(), |(d, _)| d.to_owned()) };
                        todo.push(Do::Explore(explorer::Act::ShowInFiles(dir)));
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
                Do::OpenAt(full, line) => {
                    self.open(full.clone(), ctx);
                    self.goto = Some((full, line));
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
    fn a_folder_read_later_goes_in_its_place_with_its_own_counts() {
        let mut man = e("src/manifest", true);
        man.unread = true;
        let t = vec![e("src", true), man, e("src/svbt.sh", false)];
        let sub = TreeView { entries: vec![e("lane", true), e("lane/x.R", false)], files: 1, bytes: 9, ..Default::default() };
        let deep: HashMap<String, TreeView> = [("src/manifest".to_owned(), sub)].into();
        let m = spliced(&t, &deep);
        let got: Vec<(&str, u16)> = m.iter().map(|e| (e.path.as_str(), e.depth)).collect();
        assert_eq!(got, [("src", 0), ("src/manifest", 1), ("src/manifest/lane", 2), ("src/manifest/lane/x.R", 3), ("src/svbt.sh", 1)]);
        assert!(!m[1].unread && m[1].files == 1 && m[1].bytes == 9);
        assert_eq!(ancestors("a/b/c"), ["a", "a/b"]);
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

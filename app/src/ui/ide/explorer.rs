//! The Files pane as an explorer, the way any IDE has one (operator,
//! 2026-12-11: "Files > New File is extremely limited, anywhere in cove where
//! we restrict the user in a way a normal IDE wouldnt, we should improve and
//! fix to best known standards"):
//!   - New file… takes any name and extension, and a path makes its folders
//!     (`src/r/apps/plot.R`); New folder…;
//!   - each file or folder's menu: Open, Rename…, Duplicate, Move to trash,
//!     Copy path, Copy relative path, and New file / New folder inside a folder;
//!   - the same New file / New folder on the listing's empty space.
//! The work is host/fileops.rs (Query::FileOp), as the person: nothing is
//! overwritten, and Delete goes to their trash, so it can be undone.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, RichText};

use super::Ide;
use crate::api::{FileText, Query};
use crate::ui::kit::theme;

/// What the explorer is asked to do, from a menu.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Act {
    NewFile(String),
    NewFolder(String),
    Rename(String),
    Duplicate(String),
    Trash(String),
    CopyPath(String),
    CopyRelative(String),
    /// The Tree tab, opened down to this path (operator, 2026-12-16:
    /// "improve consistency between those two tabs").
    ShowInTree(String),
    /// Files, listing this folder.
    ShowInFiles(String),
    /// A .docx, .tex, .html … brought in as a .qmd beside it (host/import.rs).
    Import(String),
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    File,
    Folder,
    Rename,
    Trash,
}

/// The small window that asks for a name, or for a yes to the trash.
pub(crate) struct Ask {
    kind: Kind,
    /// The folder a new one goes in, or the path renamed or trashed.
    at: String,
    typed: String,
    focused: bool,
    busy: bool,
}

/// An answer from the host: the operation, its path before, and the path made.
pub(crate) type Done = Arc<Mutex<Vec<(String, String, Result<String, String>)>>>;

/// The menu a file or folder's row opens on a right click.
pub(crate) fn row_menu(ui: &mut egui::Ui, full: &str, dir: bool, acts: &mut Vec<Act>) {
    if dir {
        if ui.button("New file…").clicked() {
            acts.push(Act::NewFile(full.to_owned()));
        }
        if ui.button("New folder…").clicked() {
            acts.push(Act::NewFolder(full.to_owned()));
        }
        ui.separator();
    }
    if !dir && crate::project::manuscript::import_format(full).is_some() {
        if ui.button("Bring in as Quarto").on_hover_text("write a .qmd beside it with Pandoc, open it beside its page, and say in one line each what did not come across").clicked() {
            acts.push(Act::Import(full.to_owned()));
        }
        ui.separator();
    }
    if ui.button("Rename…").on_hover_text("F2 does the same in most editors; here, from this menu").clicked() {
        acts.push(Act::Rename(full.to_owned()));
    }
    if ui.button("Duplicate").clicked() {
        acts.push(Act::Duplicate(full.to_owned()));
    }
    if ui.button("Move to trash").on_hover_text("into your trash (~/.local/share/Trash), where it can be restored").clicked() {
        acts.push(Act::Trash(full.to_owned()));
    }
    ui.separator();
    if ui.button("Copy path").clicked() {
        acts.push(Act::CopyPath(full.to_owned()));
    }
    if ui.button("Copy relative path").clicked() {
        acts.push(Act::CopyRelative(full.to_owned()));
    }
}

/// The menu on the listing's empty space: new things in the folder shown.
pub(crate) fn space_menu(ui: &mut egui::Ui, dir: &str, acts: &mut Vec<Act>) {
    if ui.button("New file…").clicked() {
        acts.push(Act::NewFile(dir.to_owned()));
    }
    if ui.button("New folder…").clicked() {
        acts.push(Act::NewFolder(dir.to_owned()));
    }
}

/// `typed` under `dir`: relative, any depth, no way out.
pub fn joined(dir: &str, typed: &str) -> Result<String, String> {
    let t = typed.trim().trim_start_matches("./").trim_end_matches('/');
    if t.is_empty() {
        return Err("give it a name".into());
    }
    if t.starts_with('/') || t.split('/').any(|c| c == ".." || c.is_empty()) || t.contains('\0') {
        return Err("a name, or a path inside this folder (src/app.R) - no .. and no leading /".into());
    }
    Ok(format!("{}/{t}", dir.trim_end_matches('/')))
}

fn parent(p: &str) -> &str {
    p.rsplit_once('/').map_or("", |(d, _)| d)
}

fn name(p: &str) -> &str {
    p.rsplit('/').next().unwrap_or(p)
}

impl Ide {
    /// Carry out what a menu asked for.
    pub(crate) fn explorer_act(&mut self, act: Act, ctx: &egui::Context) {
        let ask = |kind, at: &str, typed: String| Some(Ask { kind, at: at.to_owned(), typed, focused: false, busy: false });
        match act {
            Act::NewFile(d) => self.file_ask = ask(Kind::File, &d, String::new()),
            Act::NewFolder(d) => self.file_ask = ask(Kind::Folder, &d, String::new()),
            Act::Rename(p) => self.file_ask = ask(Kind::Rename, &p, name(&p).to_owned()),
            Act::Trash(p) => self.file_ask = ask(Kind::Trash, &p, String::new()),
            Act::Duplicate(p) => self.file_op("copy", &p, "", ctx),
            Act::CopyPath(p) => ctx.copy_text(p),
            Act::CopyRelative(p) => {
                let root = self.domain.as_ref().map(|d| d.path.trim_end_matches('/').to_owned()).unwrap_or_default();
                ctx.copy_text(p.strip_prefix(&format!("{root}/")).unwrap_or(&p).to_owned());
            }
            Act::ShowInTree(p) => {
                self.structure.reveal(&p);
                self.bring(super::Tab::Tree);
            }
            Act::ShowInFiles(dir) => {
                self.set_folder(&dir, ctx);
                self.bring(super::Tab::Files);
            }
            Act::Import(p) => {
                let (done, c, from) = (self.import_done.clone(), ctx.clone(), name(&p).to_owned());
                self.backend.query(Query::Import { path: p }, ctx, move |r: Result<crate::api::Imported, String>| {
                    done.lock().unwrap().push((from, r));
                    c.request_repaint();
                });
            }
        }
    }

    fn file_op(&self, op: &str, path: &str, to: &str, ctx: &egui::Context) {
        let (done, c, op_s, from) = (self.file_done.clone(), ctx.clone(), op.to_owned(), path.to_owned());
        self.backend.query(Query::FileOp { op: op.to_owned(), path: path.to_owned(), to: to.to_owned() }, ctx, move |r: Result<FileText, String>| {
            done.lock().unwrap().push((op_s, from, r.map(|f| f.path)));
            c.request_repaint();
        });
    }

    /// Answers in: the listing again, a new file opened, open tabs following
    /// a rename, trashed files' tabs closed (unless they hold unsaved work).
    pub(crate) fn explorer_poll(&mut self, ctx: &egui::Context) {
        // A document brought in: open beside its page, its notes on top.
        for (from, r) in std::mem::take(&mut *self.import_done.lock().unwrap()) {
            match r {
                Err(e) => Ide::fail(&self.errors, format!("bring in: {e}")),
                Ok(i) => {
                    self.import_notes.insert(i.path.clone(), (from, i.notes));
                    super::set_editor_page(ctx, true);
                    self.open(i.path, ctx);
                    self.files_stale.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }
        let done: Vec<_> = std::mem::take(&mut *self.file_done.lock().unwrap());
        for (op, from, r) in done {
            match r {
                Err(e) => {
                    // The window stays open with the reason, so the name can be fixed.
                    if let Some(a) = self.file_ask.as_mut().filter(|a| a.busy) {
                        a.busy = false;
                    }
                    Ide::fail(&self.errors, format!("{op}: {e}"));
                }
                Ok(made) => {
                    if self.file_ask.as_ref().is_some_and(|a| a.busy) {
                        self.file_ask = None;
                    }
                    let under = |p: &str, root: &str| p == root || p.strip_prefix(root).is_some_and(|r| r.starts_with('/'));
                    match op.as_str() {
                        "file" => {
                            self.open(made, ctx);
                            self.show_lower(super::Lower::Files);
                        }
                        "rename" => {
                            for d in self.docs.iter_mut().filter(|d| under(&d.path, &from)) {
                                d.path = format!("{made}{}", &d.path[from.len()..]);
                            }
                        }
                        "trash" => {
                            while let Some(i) = self.docs.iter().position(|d| under(&d.path, &from) && !d.dirty()) {
                                self.close(i);
                            }
                        }
                        _ => {}
                    }
                    self.files_stale.store(true, std::sync::atomic::Ordering::Relaxed);
                }
            }
        }
    }

    /// The window that asks for a name (or a yes), while one is asked for.
    pub(crate) fn explorer_dialog(&mut self, ctx: &egui::Context) {
        let Some(mut a) = self.file_ask.take() else { return };
        let (title, button) = match a.kind {
            Kind::File => (format!("New file in {}", name(&a.at)), "Create"),
            Kind::Folder => (format!("New folder in {}", name(&a.at)), "Create"),
            Kind::Rename => (format!("Rename {}", name(&a.at)), "Rename"),
            Kind::Trash => (format!("Move {} to the trash?", name(&a.at)), "Move to trash"),
        };
        let mut open = true;
        let mut go = None;
        let mut cancel = false;
        egui::Window::new(RichText::new(title).font(theme::display(15.0))).id(egui::Id::new("files-explorer-ask")).order(egui::Order::Foreground).open(&mut open).collapsible(false).resizable(false).default_width(440.0).show(ctx, |ui| {
            let target = match a.kind {
                Kind::Trash => Ok(a.at.clone()),
                Kind::Rename => joined(parent(&a.at), &a.typed),
                _ => joined(&a.at, &a.typed),
            };
            if a.kind == Kind::Trash {
                ui.label(RichText::new(&a.at).monospace().size(12.5).color(theme::text_strong()));
                ui.label(RichText::new("It goes to your trash (~/.local/share/Trash), where it can be restored.").size(13.0).color(theme::text()));
            } else {
                let hint = match a.kind {
                    Kind::File => "name.ext, or a path: src/r/apps/plot.R",
                    Kind::Folder => "name, or a path: data/raw",
                    _ => "new name, or a path inside this folder",
                };
                let e = ui.add(egui::TextEdit::singleline(&mut a.typed).hint_text(hint).desired_width(f32::INFINITY).font(egui::TextStyle::Monospace));
                if !a.focused {
                    a.focused = true;
                    e.request_focus();
                    // A rename selects the name without its extension, as editors do.
                    if a.kind == Kind::Rename {
                        let stem = a.typed.rsplit_once('.').filter(|(s, _)| !s.is_empty()).map_or(a.typed.chars().count(), |(s, _)| s.chars().count());
                        let mut st = egui::text_edit::TextEditState::load(ctx, e.id).unwrap_or_default();
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(0), egui::text::CCursor::new(stem))));
                        st.store(ctx, e.id);
                    }
                }
                match &target {
                    Ok(t) => {
                        ui.label(RichText::new(t).monospace().size(12.0).color(theme::text()));
                    }
                    Err(why) if !a.typed.trim().is_empty() => {
                        ui.label(RichText::new(format!("✕ {why}")).size(13.0).strong().color(theme::text_strong()));
                    }
                    Err(_) => {}
                }
                if e.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    if let Ok(t) = &target {
                        go = Some(t.clone());
                    }
                }
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if a.busy {
                    ui.add(crate::ui::kit::spinner::Spinner::new());
                } else if ui.add_enabled(target.is_ok(), theme::primary_button(button)).clicked() {
                    go = target.clone().ok();
                }
                if ui.button("Cancel").clicked() {
                    cancel = true;
                }
            });
        });
        if cancel || !open || ui_escape(ctx) {
            return;
        }
        if let Some(t) = go.filter(|_| !a.busy) {
            if a.kind == Kind::Rename && t == a.at {
                return;
            }
            a.busy = true;
            match a.kind {
                Kind::File => self.file_op("file", &t, "", ctx),
                Kind::Folder => self.file_op("folder", &t, "", ctx),
                Kind::Rename => self.file_op("rename", &a.at, &t, ctx),
                Kind::Trash => self.file_op("trash", &a.at, "", ctx),
            }
        }
        self.file_ask = Some(a);
    }
}

fn ui_escape(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.key_pressed(egui::Key::Escape))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_typed_name_stays_inside_its_folder() {
        assert_eq!(joined("/p/site", "notes.md").unwrap(), "/p/site/notes.md");
        assert_eq!(joined("/p/site/", "src/r/apps/plot.R").unwrap(), "/p/site/src/r/apps/plot.R");
        assert_eq!(joined("/p/site", "./Dockerfile").unwrap(), "/p/site/Dockerfile");
        assert!(joined("/p/site", "").is_err());
        assert!(joined("/p/site", "../other/x").is_err());
        assert!(joined("/p/site", "/etc/x").is_err());
        assert!(joined("/p/site", "a//b").is_err());
    }
}

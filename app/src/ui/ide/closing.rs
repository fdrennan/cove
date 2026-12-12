//! Closing a file and saving it the way any editor does (operator,
//! 2026-12-11: "anywhere in cove where we restrict the user in a way a
//! normal IDE wouldnt, we should improve and fix"):
//!   - a tab with unsaved changes asks Save / Don't save / Cancel before it
//!     closes; closing used to throw the changes away;
//!   - a save the disk refuses leaves the file unsaved, so nothing is lost
//!     on the next close; the tab went on reading as saved;
//!   - Ctrl+W closes the file in front, Ctrl+Shift+T reopens the last one
//!     closed, Ctrl+Tab / Ctrl+Shift+Tab step through the open files;
//!   - each file tab's menu: Close, Close others, Close to the right, Close
//!     saved, Close all, Copy path, Copy relative path, Reveal in Files.

use std::sync::{Arc, Mutex};

use eframe::egui::{self, Key, Modifiers, RichText};

use super::Ide;
use crate::ui::kit::theme;

/// A save's answer: the file, what it read as saved before, the text sent,
/// and whether the disk took it.
pub(crate) type SaveBack = Arc<Mutex<Vec<(String, String, String, bool)>>>;

/// What a file tab's menu asks for.
pub(crate) enum TabAct {
    Close(usize),
    Others(usize),
    Right(usize),
    Saved,
    All,
    CopyPath(usize),
    CopyRelative(usize),
    Reveal(usize),
}

/// The file tab's right-click menu.
pub(crate) fn tab_menu(ui: &mut egui::Ui, i: usize, n: usize, titled: bool, acts: &mut Vec<TabAct>) {
    if ui.button("Close").clicked() {
        acts.push(TabAct::Close(i));
    }
    if n > 1 {
        if ui.button("Close others").clicked() {
            acts.push(TabAct::Others(i));
        }
        if i + 1 < n && ui.button("Close to the right").clicked() {
            acts.push(TabAct::Right(i));
        }
    }
    if ui.button("Close saved").on_hover_text("every file with no unsaved changes").clicked() {
        acts.push(TabAct::Saved);
    }
    if ui.button("Close all").clicked() {
        acts.push(TabAct::All);
    }
    if titled {
        ui.separator();
        if ui.button("Copy path").clicked() {
            acts.push(TabAct::CopyPath(i));
        }
        if ui.button("Copy relative path").clicked() {
            acts.push(TabAct::CopyRelative(i));
        }
        if ui.button("Reveal in Files").clicked() {
            acts.push(TabAct::Reveal(i));
        }
    }
}

impl Ide {
    /// Close the file at `i`, asking first when it has unsaved changes.
    pub(crate) fn ask_close(&mut self, i: usize) {
        let Some(d) = self.docs.get(i) else { return };
        if d.dirty() && d.table.is_none() {
            self.close_ask = Some(d.path.clone());
            self.cur = i;
        } else {
            self.close_now(i);
        }
    }

    /// Several at once: the saved ones close, and the first unsaved one asks
    /// (the rest stay open, as they were).
    fn close_many(&mut self, mut keep: impl FnMut(usize, &super::Doc) -> bool) {
        let paths: Vec<String> = self.docs.iter().enumerate().filter(|(i, d)| !keep(*i, d)).map(|(_, d)| d.path.clone()).collect();
        for p in paths {
            if let Some(i) = self.docs.iter().position(|d| d.path == p) {
                if self.docs[i].dirty() && self.docs[i].table.is_none() {
                    if self.close_ask.is_none() {
                        self.close_ask = Some(p);
                        self.cur = i;
                    }
                } else {
                    self.close_now(i);
                }
            }
        }
    }

    /// Closed, and remembered for Ctrl+Shift+T when it is a file on disk.
    pub(crate) fn close_now(&mut self, i: usize) {
        if let Some(d) = self.docs.get(i) {
            if !d.untitled() && d.table.is_none() {
                self.closed_files.retain(|p| p != &d.path);
                self.closed_files.push(d.path.clone());
                if self.closed_files.len() > 20 {
                    self.closed_files.remove(0);
                }
            }
        }
        self.close(i);
    }

    pub(crate) fn file_tab_act(&mut self, a: TabAct, ctx: &egui::Context) {
        let root = self.domain.as_ref().map(|d| d.path.trim_end_matches('/').to_owned()).unwrap_or_default();
        match a {
            TabAct::Close(i) => self.ask_close(i),
            TabAct::Others(i) => self.close_many(|j, _| j == i),
            TabAct::Right(i) => self.close_many(|j, _| j <= i),
            TabAct::Saved => self.close_many(|_, d| d.dirty()),
            TabAct::All => self.close_many(|_, _| false),
            TabAct::CopyPath(i) => {
                if let Some(d) = self.docs.get(i) {
                    ctx.copy_text(d.path.clone());
                }
            }
            TabAct::CopyRelative(i) => {
                if let Some(d) = self.docs.get(i) {
                    ctx.copy_text(d.path.strip_prefix(&format!("{root}/")).unwrap_or(&d.path).to_owned());
                }
            }
            TabAct::Reveal(i) => {
                if let Some((dir, _)) = self.docs.get(i).and_then(|d| d.path.rsplit_once('/')) {
                    let dir = dir.to_owned();
                    self.list(&dir, ctx);
                    self.bring(super::Tab::Files);
                }
            }
        }
    }

    /// The editor's keys for its files, read once a frame.
    pub(crate) fn file_keys(&mut self, ctx: &egui::Context) {
        let cmd_shift = Modifiers::COMMAND | Modifiers::SHIFT;
        // Most specific first: consume_key ignores an extra Shift.
        let (reopen, close, prev, next) = ctx.input_mut(|i| {
            (
                i.consume_key(cmd_shift, Key::T),
                i.consume_key(Modifiers::COMMAND, Key::W),
                i.consume_key(Modifiers::CTRL | Modifiers::SHIFT, Key::Tab),
                i.consume_key(Modifiers::CTRL, Key::Tab),
            )
        });
        if close && !self.docs.is_empty() {
            self.ask_close(self.cur);
        }
        if reopen {
            if let Some(p) = self.closed_files.pop() {
                self.open(p, ctx);
                self.show_lower(super::Lower::Files);
            }
        }
        let n = self.docs.len();
        if n > 1 && (next || prev) {
            self.cur = if prev { (self.cur + n - 1) % n } else { (self.cur + 1) % n };
            self.save_as = None;
        }
    }

    /// Answers to saves: one the disk refused goes back to unsaved; one that
    /// was asked for by Save-then-close closes its tab.
    pub(crate) fn save_poll(&mut self) {
        let back: Vec<_> = std::mem::take(&mut *self.save_back.lock().unwrap());
        for (path, before, sent, ok) in back {
            let Some(i) = self.docs.iter().position(|d| d.path == path) else { continue };
            if !ok {
                if self.docs[i].saved == sent {
                    self.docs[i].saved = before;
                }
                self.close_when_saved.retain(|p| p != &path);
            } else if self.close_when_saved.contains(&path) {
                self.close_when_saved.retain(|p| p != &path);
                if !self.docs[i].dirty() {
                    self.close_now(i);
                }
            }
        }
    }

    /// "Save changes to app.R?", while a close waits on it.
    pub(crate) fn close_dialog(&mut self, ctx: &egui::Context) {
        let Some(path) = self.close_ask.clone() else { return };
        let Some(i) = self.docs.iter().position(|d| d.path == path) else {
            self.close_ask = None;
            return;
        };
        let name = path.rsplit('/').next().unwrap_or(&path).to_owned();
        let (mut save, mut discard, mut cancel) = (false, false, false);
        egui::Window::new(RichText::new(format!("Save changes to {name}?")).font(theme::display(15.0)))
            .id(egui::Id::new("editor-close-ask"))
            // Foreground, so app.rs `floating` hides the App pane's site: on
            // the Middle layer the site was drawn over half of this question.
            .order(egui::Order::Foreground)
            .collapsible(false)
            .resizable(false)
            .default_width(420.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ui.label(RichText::new("Your changes are lost if you close it without saving.").size(13.0).color(theme::text()));
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    save = ui.add(theme::primary_button("Save")).clicked() || ui.input(|i| i.key_pressed(Key::Enter));
                    discard = ui.button("Don't save").clicked();
                    cancel = ui.button("Cancel").clicked() || ui.input(|i| i.key_pressed(Key::Escape));
                });
            });
        if cancel {
            self.close_ask = None;
        } else if discard {
            self.close_ask = None;
            self.close_now(i);
        } else if save {
            self.close_ask = None;
            self.cur = i;
            if self.docs[i].untitled() {
                // A new file needs a name first: Save As opens; close it after.
                self.save(ctx);
            } else {
                self.close_when_saved.push(path);
                self.save(ctx);
            }
        }
    }
}

//! The editor's line keys and its extra cursors, as other editors have them
//! (operator, 2026-12-12, "Editor keys", from the list of what Cove did not
//! let a person do that a normal IDE does):
//!   - Alt+Up / Alt+Down move the selection's lines;
//!   - Shift+Alt+Up / Down (and Ctrl+Shift+Alt, Linux's VS Code) copy them;
//!   - Ctrl+Shift+K deletes them, in files Render cannot take; in a
//!     document it stays RStudio's Render;
//!   - Ctrl+D adds the next match of the selection (the word at the cursor
//!     first), Ctrl+Shift+L every match, Alt+click a cursor there,
//!     Ctrl+Alt+Up / Down a cursor on the line above or below; Esc or a
//!     plain click goes back to one.
//! The text work is in editor/editkeys.rs and editor/multi.rs, tested there.

use eframe::egui::{self, Key};

use super::Ide;
use crate::ui::editor::editkeys as ek;
use crate::ui::editor::multi::{self, Op, Sel};

enum Act {
    Line(ek::Edit),
    Next,
    All,
    Beside(bool),
    Keys(Op),
    Copy(bool),
    Clear,
}

fn set_range(ctx: &egui::Context, id: egui::Id, (a, c): Sel) {
    let mut st = egui::text_edit::TextEditState::load(ctx, id).unwrap_or_default();
    st.cursor.set_char_range(Some(egui::text::CCursorRange::two(egui::text::CCursor::new(a), egui::text::CCursor::new(c))));
    st.store(ctx, id);
}

impl Ide {
    /// The extra cursors of the file in front, when it has any.
    fn extra(&self, id: egui::Id) -> Vec<Sel> {
        self.multi.as_ref().filter(|(m, _)| *m == id).map(|(_, v)| v.clone()).unwrap_or_default()
    }

    /// Before the text box sees the keys: the line keys, and while there are
    /// several cursors, every typing key for all of them. True when one was
    /// taken, so `smart_keys` leaves this frame alone.
    pub(super) fn cursor_keys(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, id: egui::Id, anchor: usize, cursor: usize, unit: &str) -> bool {
        let doc = &self.docs[self.cur];
        let text = doc.text.clone();
        let renders = crate::api::renders(&doc.path);
        let extra = self.extra(id);
        let several = !extra.is_empty();
        let mut act: Option<Act> = None;
        ui.input_mut(|i| {
            i.events.retain(|e| {
                if act.is_some() {
                    return true;
                }
                let found = match e {
                    egui::Event::Key { key: k @ (Key::ArrowUp | Key::ArrowDown), pressed: true, modifiers: m, .. } if m.alt => {
                        let up = *k == Key::ArrowUp;
                        if m.shift {
                            Some(Act::Line(ek::copy_lines(&text, anchor, cursor, up)))
                        } else if m.command {
                            Some(Act::Beside(up))
                        } else {
                            // At the top or bottom there is nowhere to go, and
                            // the key is still the editor's.
                            Some(ek::move_lines(&text, anchor, cursor, up).map_or(Act::Clear, Act::Line))
                        }
                    }
                    egui::Event::Key { key: Key::K, pressed: true, modifiers: m, .. } if m.command && m.shift && !renders => Some(Act::Line(ek::delete_lines(&text, anchor, cursor))),
                    egui::Event::Key { key: Key::D, pressed: true, modifiers: m, .. } if m.command && !m.shift && !m.alt => Some(Act::Next),
                    egui::Event::Key { key: Key::L, pressed: true, modifiers: m, .. } if m.command && m.shift => Some(Act::All),
                    _ if !several => None,
                    egui::Event::Key { key: Key::Escape, pressed: true, .. } => {
                        // Esc goes on to close a snippet or the find bar too.
                        act = Some(Act::Clear);
                        return true;
                    }
                    // Undo and redo put back one cursor's text and selection.
                    egui::Event::Key { key: Key::Z | Key::Y, pressed: true, modifiers: m, .. } if m.command => {
                        act = Some(Act::Clear);
                        return true;
                    }
                    egui::Event::Text(t) => Some(Act::Keys(Op::Insert(t.clone()))),
                    egui::Event::Paste(t) => Some(Act::Keys(Op::Insert(t.replace("\r\n", "\n")))),
                    egui::Event::Copy => Some(Act::Copy(false)),
                    egui::Event::Cut => Some(Act::Copy(true)),
                    egui::Event::Key { key, pressed: true, modifiers: m, .. } if !m.alt && (!m.command || matches!(key, Key::ArrowLeft | Key::ArrowRight)) => match key {
                        Key::Enter if !m.shift => Some(Act::Keys(Op::Newline)),
                        Key::Tab if !m.shift => Some(Act::Keys(Op::Insert(unit.to_owned()))),
                        Key::Backspace => Some(Act::Keys(Op::Back)),
                        Key::Delete => Some(Act::Keys(Op::Del)),
                        Key::ArrowLeft => Some(Act::Keys(Op::Left(m.command, m.shift))),
                        Key::ArrowRight => Some(Act::Keys(Op::Right(m.command, m.shift))),
                        Key::ArrowUp => Some(Act::Keys(Op::Up(m.shift))),
                        Key::ArrowDown => Some(Act::Keys(Op::Down(m.shift))),
                        Key::Home => Some(Act::Keys(Op::Home(m.shift))),
                        Key::End => Some(Act::Keys(Op::End(m.shift))),
                        _ => None,
                    },
                    _ => None,
                };
                match found {
                    Some(a) => {
                        act = Some(a);
                        false
                    }
                    None => true,
                }
            });
        });
        let Some(act) = act else { return false };
        let mut sels: Vec<Sel> = vec![(anchor, cursor)];
        sels.extend(extra);
        match act {
            Act::Clear => {
                self.multi = None;
                return false;
            }
            Act::Line(e) => {
                self.multi = None;
                self.docs[self.cur].text = e.text;
                set_range(ctx, id, (e.anchor, e.cursor));
            }
            Act::Next => {
                if anchor == cursor {
                    // Nothing selected: the word at the cursor first.
                    let w = ek::word_at(&text, cursor);
                    if w.0 == w.1 {
                        return true;
                    }
                    set_range(ctx, id, w);
                } else if let Some(m) = multi::next_match(&text, &sels) {
                    // The new match leads, as in VS Code, so the view goes to it.
                    set_range(ctx, id, m);
                    self.multi = Some((id, sels.clone()));
                }
            }
            Act::All => {
                let (lo, hi) = if anchor == cursor { ek::word_at(&text, cursor) } else { (anchor.min(cursor), anchor.max(cursor)) };
                let needle: String = text.chars().skip(lo).take(hi - lo).collect();
                let all = multi::matches(&text, &needle);
                if let Some(at) = all.iter().position(|m| m.0 == lo) {
                    let mut rest = all.clone();
                    let first = rest.remove(at);
                    set_range(ctx, id, first);
                    self.multi = (!rest.is_empty()).then_some((id, rest));
                }
            }
            Act::Beside(up) => {
                if let Some(s) = multi::cursor_beside(&text, &sels, up) {
                    let mut rest = sels[1..].to_vec();
                    rest.push(s);
                    self.multi = Some((id, rest));
                }
            }
            Act::Copy(cut) => {
                let mut ordered = sels.clone();
                ordered.sort_by_key(|s| s.0.min(s.1));
                let pieces: Vec<String> = ordered.iter().map(|s| text.chars().skip(s.0.min(s.1)).take(s.0.abs_diff(s.1)).collect()).collect();
                ctx.copy_text(pieces.join("\n"));
                if cut {
                    self.apply_all(ctx, id, &text, &sels, &Op::Insert(String::new()));
                }
            }
            Act::Keys(op) => self.apply_all(ctx, id, &text, &sels, &op),
        }
        ctx.request_repaint();
        true
    }

    fn apply_all(&mut self, ctx: &egui::Context, id: egui::Id, text: &str, sels: &[Sel], op: &Op) {
        let (t, mut out) = multi::apply(text, sels, op);
        self.docs[self.cur].text = t;
        let first = out.remove(0);
        set_range(ctx, id, first);
        self.multi = (!out.is_empty()).then_some((id, out));
    }

    /// After the text box: Alt+click adds a cursor where egui's was, a plain
    /// click goes back to one, and the extra cursors are drawn the way the
    /// box draws its own.
    /// A free function: the editor draws inside a borrow of `Ide`'s fields.
    pub(super) fn cursor_paint(multi: &mut Option<(egui::Id, Vec<Sel>)>, ui: &egui::Ui, id: egui::Id, te: &egui::Response, galley: &egui::Galley, gpos: egui::Pos2, before: Option<Sel>) {
        let extra_of = |m: &Option<(egui::Id, Vec<Sel>)>| m.as_ref().filter(|(d, _)| *d == id).map(|(_, v)| v.clone()).unwrap_or_default();
        // On the press, as other editors do, and on Esc held down: Esc is
        // taken first by the completion list when one is open, and a click
        // under a loaded box's slow frames did not always read as one
        // (headless test, 2026-12-12: the old cursors stayed and typing went
        // to them too).
        if ui.input(|i| i.keys_down.contains(&egui::Key::Escape)) {
            *multi = None;
        }
        if te.hovered() && ui.input(|i| i.pointer.primary_pressed()) {
            if ui.input(|i| i.modifiers.alt) {
                if let Some(b) = before {
                    let mut rest = extra_of(multi);
                    rest.push(b);
                    *multi = Some((id, rest));
                }
            } else {
                *multi = None;
            }
        }
        let extra = extra_of(multi);
        if extra.is_empty() {
            return;
        }
        let v = ui.visuals();
        let (fill, caret) = (v.selection.bg_fill, v.text_cursor.stroke);
        let p = ui.painter();
        let at = |c: usize| galley.pos_from_cursor(egui::text::CCursor::new(c)).translate(gpos.to_vec2());
        for &(a, c) in &extra {
            let (lo, hi) = (a.min(c), a.max(c));
            if lo < hi {
                // One band per laid-out row the selection crosses.
                let mut start = 0usize;
                for row in &galley.rows {
                    let n: usize = row.char_count_including_newline().into();
                    let (rs, re) = (start, start + n);
                    start = re;
                    let (s, e) = (lo.max(rs), hi.min(re));
                    if s >= e {
                        continue;
                    }
                    let (l, r) = (at(s), at(e.min(rs + usize::from(row.char_count_excluding_newline()))));
                    let right = if hi > rs + usize::from(row.char_count_excluding_newline()) && row.ends_with_newline { r.left() + 6.0 } else { r.left() };
                    p.rect_filled(egui::Rect::from_min_max(l.min, egui::pos2(right.max(l.left() + 1.0), l.max.y)), 0.0, fill);
                }
            }
            let r = at(c);
            p.line_segment([r.left_top(), r.left_bottom()], egui::Stroke::new(caret.width.max(2.0), caret.color));
        }
    }
}

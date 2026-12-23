//! Cove's icons, drawn as shapes, and its register of controls. The fonts Cove
//! ships (Inter, JetBrains Mono) have no emoji, so 🎙 and 📎 drew as boxes or
//! dots on a phone (operator, 2026-10-15: "could be improved and cleaner");
//! these draw the same everywhere, at any size.
//!
//! - `Icon` + `button`: the round buttons of the agent composer.
//! - `Glyph` + `paint`: line glyphs on a 16-unit grid.
//! - `Ctl` + `ctl::*`: every control a bar draws - its glyph, word and tip -
//!   registered once; bar.rs draws them (operator, 2026-11-25: "establish a
//!   centralized icon registry and shared navigation components").

use eframe::egui::{self, Color32, Sense, Stroke};

use crate::ui::kit::theme;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// Attach a file.
    Plus,
    /// Speak.
    Mic,
    /// Stop (recording, a run).
    Stop,
    /// Send.
    Send,
    /// Listen: keep the mic open (a point with sound waves either side).
    Listen,
    /// Speak: a speaker with its waves - the agent answers aloud.
    Speak,
}

/// A round button `d` across: `fill` behind, the icon in `fg`.
pub fn button(ui: &mut egui::Ui, icon: Icon, d: f32, fill: Color32, fg: Color32, enabled: bool) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(d, d), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let c = rect.center();
    let hot = enabled && resp.hovered();
    let fill = if !enabled { fill.gamma_multiply(0.45) } else if hot { fill.gamma_multiply(1.25) } else { fill };
    let fg = if enabled { fg } else { fg.gamma_multiply(0.45) };
    p.circle_filled(c, d / 2.0, fill);
    let s = d / 30.0; // drawn on a 30-unit grid
    let st = Stroke::new(1.8 * s, fg);
    match icon {
        Icon::Plus => {
            p.line_segment([c - egui::vec2(6.5 * s, 0.0), c + egui::vec2(6.5 * s, 0.0)], st);
            p.line_segment([c - egui::vec2(0.0, 6.5 * s), c + egui::vec2(0.0, 6.5 * s)], st);
        }
        Icon::Mic => {
            // The capsule, the cradle under it, the stem and the foot.
            let cap = egui::Rect::from_center_size(c - egui::vec2(0.0, 3.0 * s), egui::vec2(6.0 * s, 11.0 * s));
            p.rect_stroke(cap, 3.0 * s, st, egui::StrokeKind::Middle);
            let r = 6.5 * s;
            let ctr = c - egui::vec2(0.0, 1.5 * s);
            let pts: Vec<egui::Pos2> = (0..=12).map(|i| {
                let a = std::f32::consts::PI * i as f32 / 12.0;
                ctr + egui::vec2(-r * a.cos(), r * a.sin())
            }).collect();
            p.add(egui::Shape::line(pts, st));
            p.line_segment([ctr + egui::vec2(0.0, r), ctr + egui::vec2(0.0, r + 3.0 * s)], st);
            p.line_segment([ctr + egui::vec2(-3.5 * s, r + 3.0 * s), ctr + egui::vec2(3.5 * s, r + 3.0 * s)], st);
        }
        Icon::Stop => {
            p.rect_filled(egui::Rect::from_center_size(c, egui::vec2(9.0 * s, 9.0 * s)), 2.0 * s, fg);
        }
        Icon::Listen => {
            p.circle_filled(c, 2.2 * s, fg);
            for (r, a) in [(6.0 * s, 0.75_f32), (10.5 * s, 0.7)] {
                for side in [1.0_f32, -1.0] {
                    let pts: Vec<egui::Pos2> = (0..=8).map(|i| {
                        let t = -a + 2.0 * a * i as f32 / 8.0;
                        c + egui::vec2(side * r * t.cos(), r * t.sin())
                    }).collect();
                    p.add(egui::Shape::line(pts, st));
                }
            }
        }
        Icon::Speak => {
            // The speaker's box and cone, then two waves to its right.
            let o = c - egui::vec2(3.5 * s, 0.0);
            let body = [o + egui::vec2(-5.0 * s, -2.8 * s), o + egui::vec2(-2.0 * s, -2.8 * s), o + egui::vec2(2.5 * s, -6.5 * s),
                        o + egui::vec2(2.5 * s, 6.5 * s), o + egui::vec2(-2.0 * s, 2.8 * s), o + egui::vec2(-5.0 * s, 2.8 * s)];
            p.add(egui::Shape::convex_polygon(body.to_vec(), fg, Stroke::NONE));
            for (r, a) in [(5.5 * s, 0.7_f32), (9.5 * s, 0.65)] {
                let pts: Vec<egui::Pos2> = (0..=8).map(|i| {
                    let t = -a + 2.0 * a * i as f32 / 8.0;
                    o + egui::vec2(1.5 * s + r * t.cos(), r * t.sin())
                }).collect();
                p.add(egui::Shape::line(pts, st));
            }
        }
        Icon::Send => {
            // An arrow up.
            let top = c - egui::vec2(0.0, 7.0 * s);
            p.line_segment([c + egui::vec2(0.0, 7.0 * s), top], Stroke::new(2.2 * s, fg));
            p.line_segment([top, top + egui::vec2(-5.5 * s, 5.5 * s)], Stroke::new(2.2 * s, fg));
            p.line_segment([top, top + egui::vec2(5.5 * s, 5.5 * s)], Stroke::new(2.2 * s, fg));
        }
    }
    if hot {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    resp
}

/// The quiet round button (attach, mic at rest).
pub fn quiet(ui: &mut egui::Ui, icon: Icon, d: f32) -> egui::Response {
    button(ui, icon, d, theme::surface_hi(), theme::muted(), true)
}

/// Line glyphs for rows, tabs and toolbars, drawn for the same reason as the
/// round buttons: ▸ ◆ ⤓ ⌂ ⤒ come from fonts, and are missing or misshapen on
/// a phone (operator, 2026-10-15: "may need to shift to icons on smaller
/// screens and devices"). Each fits a square `rect`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Glyph {
    Folder,
    File,
    /// A file a console runs (.R, .py, .sh, .qmd …).
    Code,
    /// A database or a table on disk.
    Data,
    /// An image or a PDF.
    Image,
    Up,
    Home,
    Refresh,
    Upload,
    Download,
    /// Full screen: four corners pointing out.
    Expand,
    /// A window with a play mark: the app in a window of its own.
    PlayWindow,
    /// Leave full screen: four corners pointing in.
    Collapse,
    /// Start: a play triangle.
    Play,
    /// Pause: two bars.
    Pause,
    /// Stop or interrupt: a square.
    Halt,
    /// Record: a dot in a ring.
    Record,
    /// Build: a hammer.
    Build,
    /// A log: lines of text.
    Logs,
    /// Open somewhere else: an arrow out of its box.
    Open,
    /// Zoom a pane to the whole workspace: one window with its title bar.
    Zoom,
    /// Put the panes back: two windows, one over the other.
    Unzoom,
    /// More: three dots.
    More,
    Back,
    Forward,
    /// Close or clear: a cross.
    Close,
    /// Live reload: the reload arrow round a dot.
    Live,
    /// New: a plus.
    Plus,
    /// Copy: two sheets, one over the other.
    Copy,
    /// Side by side: two columns of lines.
    Split,
    /// Unified: one column, lines out and in.
    Unified,
    /// Inline: one line with a word marked in it.
    Inline,
    ChevronUp,
    ChevronDown,
    Minus,
    /// Undo: an arrow turning back.
    Undo,
    /// Open every fold: arrows apart.
    Unfold,
    /// One large panel over a row of small ones (Sites' Focus).
    Focus,
    /// Four equal panels (Sites' Grid).
    Grid,
    /// Search: a lens and its handle.
    Search,
    /// Settings, Customize: a cog.
    Gear,
    /// Time, history, sessions: a clock face.
    Clock,
    /// Messages: a speech bubble.
    Chat,
    /// Account: a head and shoulders.
    Person,
    /// The Atlas: a globe, its meridian and equator.
    Globe,
    /// A handle to drag by: two columns of three dots (a sidebar tab's, on touch).
    Grip,
    /// Save: a disk, its label and its shutter.
    Save,
    /// Source a whole file: its lines, then a play triangle.
    Source,
    /// Run everything: two play triangles.
    RunAll,
    /// Run a chunk or cell: a play triangle in brackets.
    Chunk,
    /// Render: a page with a play triangle on it.
    Render,
    /// Outline: three entries, the second two indented.
    Outline,
    /// Soft wrap: a line that turns back to start the next.
    Wrap,
    /// Debug: a bug.
    Bug,
    /// A terminal: a window with a prompt.
    Terminal,
    /// Find in every file: two pages and a lens.
    FindFiles,
    /// Clear: lines struck through.
    Clear,
    /// The thread shown: a panel, its reply area above the message box, a
    /// chevron up to put it away.
    ThreadHide,
    /// The thread put away: the same panel, a chevron down to bring it back.
    ThreadShow,
    /// Credentials and connections: a key, its ring at the left.
    Key,
    /// Vim keys in the editor: a V over a bar, as a key cap.
    Vim,
    /// Format the file: a wand, a spark at its tip.
    Format,
    /// Check the file: lines of text and a tick.
    Lint,
    /// Into 3D space: a headset, its strap over it.
    Headset,
    /// Live: a dot sending waves out both ways.
    Broadcast,
    /// Hide the screen: an eye struck through.
    EyeOff,
    /// Show it again: an eye.
    Eye,
}

pub fn paint(p: &egui::Painter, rect: egui::Rect, g: Glyph, c: Color32) {
    let s = rect.width().min(rect.height()) / 16.0; // a 16-unit grid
    let o = rect.center();
    let at = |x: f32, y: f32| o + egui::vec2(x * s, y * s);
    let st = Stroke::new((1.3 * s).max(1.0), c);
    let line = |pts: &[(f32, f32)]| {
        p.add(egui::Shape::line(pts.iter().map(|&(x, y)| at(x, y)).collect(), st));
    };
    let arrow = |down: bool| {
        let (a, b) = if down { (-5.0, 2.5) } else { (2.5, -5.0) };
        line(&[(0.0, a), (0.0, b)]);
        line(&[(-3.5, b + if down { -3.5 } else { 3.5 }), (0.0, b), (3.5, b + if down { -3.5 } else { 3.5 })]);
        line(&[(-5.5, 6.0), (5.5, 6.0)]);
    };
    match g {
        Glyph::Folder => {
            line(&[(-6.5, -4.5), (-2.0, -4.5), (-0.5, -3.0), (6.5, -3.0), (6.5, 5.0), (-6.5, 5.0), (-6.5, -4.5)]);
            p.rect_filled(egui::Rect::from_min_max(at(-6.5, -1.5), at(6.5, 5.0)), 0.0, c.gamma_multiply(0.35));
        }
        Glyph::File | Glyph::Code | Glyph::Data | Glyph::Image => {
            line(&[(-4.5, -6.5), (1.5, -6.5), (4.5, -3.5), (4.5, 6.5), (-4.5, 6.5), (-4.5, -6.5)]);
            line(&[(1.5, -6.5), (1.5, -3.5), (4.5, -3.5)]);
            match g {
                Glyph::Code => {
                    line(&[(-2.5, -0.5), (2.5, -0.5)]);
                    line(&[(-2.5, 2.0), (1.0, 2.0)]);
                    line(&[(-2.5, 4.5), (2.5, 4.5)]);
                }
                Glyph::Data => {
                    p.rect_filled(egui::Rect::from_min_max(at(-2.5, -1.0), at(2.5, 4.5)), 0.0, c.gamma_multiply(0.5));
                }
                Glyph::Image => line(&[(-3.0, 4.5), (-0.5, 1.0), (1.0, 3.0), (2.0, 2.0), (3.0, 4.5)]),
                _ => {}
            }
        }
        Glyph::Up => {
            line(&[(-4.0, 6.0), (2.5, 6.0), (2.5, -4.5)]);
            line(&[(-1.0, -1.0), (2.5, -4.5), (6.0, -1.0)]);
        }
        Glyph::Home => line(&[(-6.5, 0.0), (0.0, -6.0), (6.5, 0.0), (4.5, 0.0), (4.5, 6.0), (-4.5, 6.0), (-4.5, 0.0), (-6.5, 0.0)]),
        Glyph::Refresh => {
            let pts: Vec<egui::Pos2> = (0..=20).map(|i| {
                let a = 0.6 + 5.0 * i as f32 / 20.0;
                o + egui::vec2(5.5 * s * a.cos(), 5.5 * s * a.sin())
            }).collect();
            let end = *pts.last().unwrap();
            p.add(egui::Shape::line(pts, st));
            p.add(egui::Shape::line(vec![end + egui::vec2(-3.0 * s, -1.0 * s), end, end + egui::vec2(0.5 * s, 3.0 * s)], st));
        }
        Glyph::Upload => arrow(false),
        Glyph::Download => arrow(true),
        Glyph::Expand | Glyph::Collapse => {
            // One corner, turned four ways: out at the edge, or in at the middle.
            let (e, m) = if g == Glyph::Expand { (6.5, 2.5) } else { (2.5, 6.5) };
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
                line(&[(sx * e, sy * m), (sx * e, sy * e), (sx * m, sy * e)]);
            }
        }
        Glyph::Headset => {
            line(&[(-6.5, -1.5), (6.5, -1.5), (6.5, 4.5), (2.0, 4.5), (0.0, 2.5), (-2.0, 4.5), (-6.5, 4.5), (-6.5, -1.5)]);
            line(&[(-5.0, -1.5), (-3.5, -5.0), (3.5, -5.0), (5.0, -1.5)]);
        }
        Glyph::Play => {
            p.add(egui::Shape::convex_polygon(vec![at(-4.0, -6.0), at(6.0, 0.0), at(-4.0, 6.0)], c, Stroke::NONE));
        }
        Glyph::Pause => {
            p.rect_filled(egui::Rect::from_min_max(at(-5.0, -6.0), at(-1.5, 6.0)), 1.0 * s, c);
            p.rect_filled(egui::Rect::from_min_max(at(1.5, -6.0), at(5.0, 6.0)), 1.0 * s, c);
        }
        Glyph::Record => {
            p.circle_stroke(o, 6.5 * s, st);
            p.circle_filled(o, 3.5 * s, c);
        }
        Glyph::Halt => {
            p.rect_filled(egui::Rect::from_min_max(at(-5.0, -5.0), at(5.0, 5.0)), 1.5 * s, c);
        }
        Glyph::Build => {
            // The handle, then the head across its top.
            line(&[(-5.5, 6.5), (1.5, -0.5)]);
            p.add(egui::Shape::convex_polygon(vec![at(-1.5, -4.5), at(3.0, -7.0), at(7.0, -3.0), at(4.5, 1.5)], c, Stroke::NONE));
        }
        Glyph::Logs => {
            for (y, w) in [(-5.0, 6.5), (-1.7, 4.0), (1.6, 6.5), (4.9, 3.0)] {
                line(&[(-6.5, y), (-5.0, y)]);
                line(&[(-2.5, y), (w, y)]);
            }
        }
        Glyph::Open => {
            line(&[(-1.0, -5.5), (-6.0, -5.5), (-6.0, 6.0), (5.5, 6.0), (5.5, 1.0)]);
            line(&[(0.0, 0.0), (6.5, -6.5)]);
            line(&[(1.5, -6.5), (6.5, -6.5), (6.5, -1.5)]);
        }
        // As large as Open, which it stands beside at a pane's top right.
        Glyph::Zoom => {
            line(&[(-6.0, -5.5), (6.0, -5.5), (6.0, 6.0), (-6.0, 6.0), (-6.0, -5.5)]);
            line(&[(-6.0, -2.0), (6.0, -2.0)]);
        }
        Glyph::PlayWindow => {
            line(&[(-7.0, -5.5), (7.0, -5.5), (7.0, 6.0), (-7.0, 6.0), (-7.0, -5.5)]);
            line(&[(-7.0, -2.8), (7.0, -2.8)]);
            p.add(egui::Shape::convex_polygon(vec![at(-1.8, -1.0), at(3.0, 1.7), at(-1.8, 4.4)], c, Stroke::NONE));
        }
        Glyph::Unzoom => {
            line(&[(-6.0, -2.0), (2.5, -2.0), (2.5, 6.0), (-6.0, 6.0), (-6.0, -2.0)]);
            line(&[(-2.5, -4.0), (-2.5, -5.5), (6.0, -5.5), (6.0, 2.5), (4.5, 2.5)]);
        }
        Glyph::More => {
            for x in [-5.5, 0.0, 5.5] {
                p.circle_filled(at(x, 0.0), 1.5 * s, c);
            }
        }
        Glyph::Back => line(&[(3.0, -6.0), (-3.0, 0.0), (3.0, 6.0)]),
        Glyph::Forward => line(&[(-3.0, -6.0), (3.0, 0.0), (-3.0, 6.0)]),
        Glyph::Close => {
            line(&[(-5.0, -5.0), (5.0, 5.0)]);
            line(&[(-5.0, 5.0), (5.0, -5.0)]);
        }
        Glyph::Plus => {
            line(&[(-6.0, 0.0), (6.0, 0.0)]);
            line(&[(0.0, -6.0), (0.0, 6.0)]);
        }
        Glyph::Copy => {
            line(&[(-2.5, -6.5), (6.5, -6.5), (6.5, 3.0), (-2.5, 3.0), (-2.5, -6.5)]);
            line(&[(-4.5, -3.5), (-6.5, -3.5), (-6.5, 6.5), (3.5, 6.5), (3.5, 5.0)]);
        }
        Glyph::Focus => {
            line(&[(-6.5, -6.0), (6.5, -6.0), (6.5, 1.5), (-6.5, 1.5), (-6.5, -6.0)]);
            for x in [-6.5f32, -1.5, 3.5] {
                line(&[(x, 3.5), (x + 3.0, 3.5), (x + 3.0, 6.0), (x, 6.0), (x, 3.5)]);
            }
        }
        Glyph::Grid => {
            for (x, y) in [(-6.5f32, -6.0f32), (0.75, -6.0), (-6.5, 0.75), (0.75, 0.75)] {
                line(&[(x, y), (x + 5.75, y), (x + 5.75, y + 5.25), (x, y + 5.25), (x, y)]);
            }
        }
        Glyph::Gear => {
            let ring = |r: f32| -> Vec<(f32, f32)> { (0..=24).map(|k| { let a = k as f32 / 24.0 * std::f32::consts::TAU; (r * a.cos(), r * a.sin()) }).collect() };
            line(&ring(4.2));
            line(&ring(1.6));
            for k in 0..8 {
                let a = k as f32 / 8.0 * std::f32::consts::TAU;
                line(&[(4.2 * a.cos(), 4.2 * a.sin()), (6.6 * a.cos(), 6.6 * a.sin())]);
            }
        }
        Glyph::Clock => {
            let pts: Vec<(f32, f32)> = (0..=28).map(|k| { let a = k as f32 / 28.0 * std::f32::consts::TAU; (6.0 * a.cos(), 6.0 * a.sin()) }).collect();
            line(&pts);
            line(&[(0.0, -3.8), (0.0, 0.0), (2.8, 1.8)]);
        }
        Glyph::Chat => {
            line(&[(-6.5, -5.0), (6.5, -5.0), (6.5, 3.0), (-1.0, 3.0), (-4.0, 6.0), (-4.0, 3.0), (-6.5, 3.0), (-6.5, -5.0)]);
            line(&[(-3.5, -2.0), (3.5, -2.0)]);
            line(&[(-3.5, 0.5), (1.5, 0.5)]);
        }
        Glyph::Broadcast => {
            p.circle_filled(o, 2.0 * s, c);
            for r in [4.2f32, 7.2] {
                for turn in [0.0f32, std::f32::consts::PI] {
                    let arc: Vec<(f32, f32)> = (0..=10).map(|k| { let a = turn - 0.8 + k as f32 * 0.16; (r * a.cos(), r * a.sin()) }).collect();
                    line(&arc);
                }
            }
        }
        Glyph::Eye | Glyph::EyeOff => {
            for up in [-1.0f32, 1.0] {
                let lid: Vec<(f32, f32)> = (0..=12).map(|k| { let x = -7.0 + k as f32 * 14.0 / 12.0; (x, up * 4.6 * (1.0 - (x / 7.0).powi(2))) }).collect();
                line(&lid);
            }
            p.circle_filled(o, 2.0 * s, c);
            if g == Glyph::EyeOff {
                line(&[(-6.0, 6.5), (6.0, -6.5)]);
            }
        }
        Glyph::Format => {
            line(&[(-6.5, 6.5), (2.0, -2.0)]);
            line(&[(4.5, -7.5), (4.5, -1.5)]);
            line(&[(1.5, -4.5), (7.5, -4.5)]);
            line(&[(-4.5, -6.5), (-4.5, -3.5)]);
            line(&[(-6.0, -5.0), (-3.0, -5.0)]);
        }
        Glyph::Lint => {
            line(&[(-7.0, -5.5), (6.5, -5.5)]);
            line(&[(-7.0, -1.5), (2.0, -1.5)]);
            line(&[(-7.0, 2.5), (-2.5, 2.5)]);
            line(&[(-0.5, 3.0), (2.0, 6.0), (7.0, -0.5)]);
        }
        Glyph::Vim => {
            line(&[(-5.5, -6.0), (0.0, 4.0), (5.5, -6.0)]);
            line(&[(-6.5, 6.5), (6.5, 6.5)]);
        }
        Glyph::Key => {
            let ring: Vec<(f32, f32)> = (0..=20).map(|k| { let a = k as f32 / 20.0 * std::f32::consts::TAU; (-3.4 + 3.0 * a.cos(), 3.0 * a.sin()) }).collect();
            line(&ring);
            line(&[(-0.4, 0.0), (6.8, 0.0)]);
            line(&[(4.2, 0.0), (4.2, 3.0)]);
            line(&[(6.4, 0.0), (6.4, 2.4)]);
        }
        Glyph::Person => {
            let head: Vec<(f32, f32)> = (0..=20).map(|k| { let a = k as f32 / 20.0 * std::f32::consts::TAU; (2.8 * a.cos(), -3.0 + 2.8 * a.sin()) }).collect();
            line(&head);
            let shoulders: Vec<(f32, f32)> = (0..=12).map(|k| { let a = std::f32::consts::PI + k as f32 / 12.0 * std::f32::consts::PI; (5.5 * a.cos(), 6.5 + 4.8 * a.sin()) }).collect();
            line(&shoulders);
            line(&[(-5.5, 6.5), (5.5, 6.5)]);
        }
        Glyph::Grip => {
            for x in [-2.5f32, 2.5] {
                for y in [-5.0f32, 0.0, 5.0] {
                    p.circle_filled(at(x, y), 1.4 * s, c);
                }
            }
        }
        Glyph::Save => {
            line(&[(-6.0, -6.0), (4.0, -6.0), (6.0, -4.0), (6.0, 6.0), (-6.0, 6.0), (-6.0, -6.0)]);
            line(&[(-3.0, -6.0), (-3.0, -2.5), (3.0, -2.5), (3.0, -6.0)]);
            line(&[(-3.5, 6.0), (-3.5, 1.5), (3.5, 1.5), (3.5, 6.0)]);
        }
        Glyph::Source => {
            line(&[(-7.0, -4.0), (-1.0, -4.0)]);
            line(&[(-7.0, 0.0), (-2.0, 0.0)]);
            line(&[(-7.0, 4.0), (-1.0, 4.0)]);
            p.add(egui::Shape::convex_polygon(vec![at(1.5, -4.5), at(7.0, 0.0), at(1.5, 4.5)], c, Stroke::NONE));
        }
        Glyph::RunAll => {
            p.add(egui::Shape::convex_polygon(vec![at(-7.0, -5.0), at(-0.5, 0.0), at(-7.0, 5.0)], c, Stroke::NONE));
            p.add(egui::Shape::convex_polygon(vec![at(0.5, -5.0), at(7.0, 0.0), at(0.5, 5.0)], c, Stroke::NONE));
        }
        Glyph::Chunk => {
            line(&[(-4.0, -6.0), (-6.5, -6.0), (-6.5, 6.0), (-4.0, 6.0)]);
            line(&[(4.0, -6.0), (6.5, -6.0), (6.5, 6.0), (4.0, 6.0)]);
            p.add(egui::Shape::convex_polygon(vec![at(-2.0, -3.5), at(3.0, 0.0), at(-2.0, 3.5)], c, Stroke::NONE));
        }
        Glyph::Render => {
            line(&[(-5.0, -7.0), (2.0, -7.0), (5.0, -4.0), (5.0, 7.0), (-5.0, 7.0), (-5.0, -7.0)]);
            line(&[(2.0, -7.0), (2.0, -4.0), (5.0, -4.0)]);
            p.add(egui::Shape::convex_polygon(vec![at(-2.0, -1.5), at(2.5, 1.5), at(-2.0, 4.5)], c, Stroke::NONE));
        }
        Glyph::Outline => {
            for (x, y, end) in [(-6.0f32, -5.0f32, 6.5f32), (-3.0, 0.0, 6.5), (-3.0, 5.0, 6.5)] {
                p.circle_filled(at(x, y), 1.3 * s, c);
                line(&[(x + 2.5, y), (end, y)]);
            }
        }
        Glyph::Wrap => {
            line(&[(-7.0, -5.0), (7.0, -5.0)]);
            line(&[(-7.0, 0.0), (4.5, 0.0), (6.5, 1.5), (6.5, 3.5), (4.5, 5.0), (0.0, 5.0)]);
            line(&[(2.0, 3.0), (0.0, 5.0), (2.0, 7.0)]);
            line(&[(-7.0, 5.0), (-3.5, 5.0)]);
        }
        Glyph::Bug => {
            let body: Vec<(f32, f32)> = (0..=24).map(|k| { let a = k as f32 / 24.0 * std::f32::consts::TAU; (3.5 * a.cos(), 1.0 + 5.0 * a.sin()) }).collect();
            line(&body);
            line(&[(-3.5, 1.0), (3.5, 1.0)]);
            for sx in [-1.0f32, 1.0] {
                line(&[(sx * 3.3, -1.5), (sx * 6.5, -3.5)]);
                line(&[(sx * 3.5, 2.0), (sx * 7.0, 2.0)]);
                line(&[(sx * 3.0, 4.5), (sx * 6.0, 7.0)]);
                line(&[(sx * 1.2, -3.8), (sx * 3.0, -7.0)]);
            }
        }
        Glyph::Terminal => {
            line(&[(-7.0, -6.0), (7.0, -6.0), (7.0, 6.0), (-7.0, 6.0), (-7.0, -6.0)]);
            line(&[(-4.0, -2.0), (-1.0, 0.5), (-4.0, 3.0)]);
            line(&[(1.0, 3.0), (4.5, 3.0)]);
        }
        Glyph::FindFiles => {
            line(&[(-7.0, -4.0), (-7.0, 6.0), (0.0, 6.0)]);
            line(&[(-4.5, -7.0), (2.5, -7.0), (2.5, -1.5)]);
            line(&[(-4.5, -7.0), (-4.5, 3.5), (-1.5, 3.5)]);
            let ring: Vec<(f32, f32)> = (0..=20).map(|k| { let a = k as f32 / 20.0 * std::f32::consts::TAU; (2.5 + 3.0 * a.cos(), 2.5 + 3.0 * a.sin()) }).collect();
            line(&ring);
            line(&[(4.7, 4.7), (7.0, 7.0)]);
        }
        Glyph::Clear => {
            line(&[(-6.5, -4.0), (6.5, -4.0)]);
            line(&[(-6.5, 0.0), (6.5, 0.0)]);
            line(&[(-6.5, 4.0), (6.5, 4.0)]);
            line(&[(-5.0, 7.0), (5.0, -7.0)]);
        }
        Glyph::ThreadHide | Glyph::ThreadShow => {
            line(&[(-7.0, -6.5), (7.0, -6.5), (7.0, 6.5), (-7.0, 6.5), (-7.0, -6.5)]);
            line(&[(-7.0, 3.0), (7.0, 3.0)]);
            if g == Glyph::ThreadHide {
                line(&[(-3.0, -0.5), (0.0, -3.5), (3.0, -0.5)]);
            } else {
                line(&[(-3.0, -3.5), (0.0, -0.5), (3.0, -3.5)]);
            }
        }
        Glyph::Globe => {
            let ell = |rx: f32, ry: f32| -> Vec<(f32, f32)> { (0..=28).map(|k| { let a = k as f32 / 28.0 * std::f32::consts::TAU; (rx * a.cos(), ry * a.sin()) }).collect() };
            line(&ell(6.2, 6.2));
            line(&ell(2.6, 6.2));
            line(&[(-6.2, 0.0), (6.2, 0.0)]);
            line(&[(-5.2, -3.2), (5.2, -3.2)]);
            line(&[(-5.2, 3.2), (5.2, 3.2)]);
        }
        Glyph::Search => {
            let pts: Vec<(f32, f32)> = (0..=24).map(|k| {
                let a = k as f32 / 24.0 * std::f32::consts::TAU;
                (-1.5 + 4.5 * a.cos(), -1.5 + 4.5 * a.sin())
            }).collect();
            line(&pts);
            line(&[(1.8, 1.8), (6.0, 6.0)]);
        }
        Glyph::Split => {
            line(&[(-6.5, -6.0), (-6.5, 6.0), (6.5, 6.0), (6.5, -6.0), (-6.5, -6.0)]);
            line(&[(0.0, -6.0), (0.0, 6.0)]);
            for y in [-2.5, 1.0] {
                line(&[(-4.5, y), (-2.0, y)]);
                line(&[(2.0, y), (4.5, y)]);
            }
        }
        Glyph::Unified => {
            line(&[(-6.5, -6.0), (-6.5, 6.0), (6.5, 6.0), (6.5, -6.0), (-6.5, -6.0)]);
            for (y, w) in [(-3.0, 3.0), (0.0, 4.5), (3.0, 2.0)] {
                line(&[(-4.5, y), (w, y)]);
            }
        }
        Glyph::Inline => {
            line(&[(-6.5, -6.0), (-6.5, 6.0), (6.5, 6.0), (6.5, -6.0), (-6.5, -6.0)]);
            line(&[(-4.5, 0.0), (4.5, 0.0)]);
            p.rect_filled(egui::Rect::from_min_max(at(-1.0, -2.0), at(3.0, 2.0)), 1.0 * s, c.gamma_multiply(0.6));
        }
        Glyph::ChevronUp => line(&[(-5.0, 2.5), (0.0, -2.5), (5.0, 2.5)]),
        Glyph::ChevronDown => line(&[(-5.0, -2.5), (0.0, 2.5), (5.0, -2.5)]),
        Glyph::Minus => line(&[(-6.0, 0.0), (6.0, 0.0)]),
        Glyph::Undo => {
            let pts: Vec<egui::Pos2> = (0..=14).map(|i| {
                let a = -std::f32::consts::FRAC_PI_2 + std::f32::consts::PI * i as f32 / 14.0;
                o + egui::vec2(1.0 * s + 5.0 * s * a.cos(), 0.5 * s + 5.0 * s * a.sin())
            }).collect();
            p.add(egui::Shape::line(pts, st));
            line(&[(1.0, -4.5), (-5.0, -4.5)]);
            line(&[(-2.5, -7.0), (-5.0, -4.5), (-2.5, -2.0)]);
        }
        Glyph::Unfold => {
            line(&[(-4.5, -3.0), (0.0, -7.0), (4.5, -3.0)]);
            line(&[(-4.5, 3.0), (0.0, 7.0), (4.5, 3.0)]);
            line(&[(-6.0, 0.0), (6.0, 0.0)]);
        }
        Glyph::Live => {
            let pts: Vec<egui::Pos2> = (0..=20).map(|i| {
                let a = 0.6 + 5.0 * i as f32 / 20.0;
                o + egui::vec2(6.0 * s * a.cos(), 6.0 * s * a.sin())
            }).collect();
            let end = *pts.last().unwrap();
            p.add(egui::Shape::line(pts, st));
            p.add(egui::Shape::line(vec![end + egui::vec2(-3.0 * s, -1.0 * s), end, end + egui::vec2(0.5 * s, 3.0 * s)], st));
            p.circle_filled(o, 2.0 * s, c);
        }
    }
}

/// A frameless toolbar button: the glyph, then `label` when there is room
/// for words. The tip always names it.
pub fn tool(ui: &mut egui::Ui, g: Glyph, label: Option<&str>, tip: &str) -> egui::Response {
    let font = egui::FontId::proportional(12.0);
    let galley = label.map(|l| ui.painter().layout_no_wrap(l.to_owned(), font, theme::text()));
    let w = 18.0 + galley.as_ref().map_or(0.0, |g| g.size().x + 4.0);
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w + 6.0, 20.0), Sense::click());
    let hot = resp.hovered();
    if hot {
        ui.painter().rect_filled(rect, 3.0, theme::surface_hi());
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    let c = if hot { theme::text_strong() } else { theme::muted() };
    let icon = egui::Rect::from_center_size(egui::pos2(rect.left() + 12.0, rect.center().y), egui::vec2(14.0, 14.0));
    paint(ui.painter(), icon, g, c);
    if let Some(gal) = galley {
        ui.painter().galley(egui::pos2(icon.right() + 4.0, rect.center().y - gal.size().y / 2.0), gal, c);
    }
    resp.on_hover_text(tip)
}

/// A control, registered once: its glyph, its word (shown, or its accessible
/// name and tip when only the glyph is), and what it does. Bars draw these
/// through bar.rs; a new control is a new constant here, not a new button.
#[derive(Clone, Copy)]
pub struct Ctl {
    pub glyph: Glyph,
    pub word: &'static str,
    pub tip: &'static str,
}

impl Ctl {
    pub const fn new(glyph: Glyph, word: &'static str, tip: &'static str) -> Ctl {
        Ctl { glyph, word, tip }
    }
    /// The same control with a tip that names its object.
    pub fn tip(self, tip: &'static str) -> Ctl {
        Ctl { tip, ..self }
    }
}

pub mod ctl {
    use super::{Ctl, Glyph};
    pub const CLOSE: Ctl = Ctl::new(Glyph::Close, "Close", "put it away");
    pub const START: Ctl = Ctl::new(Glyph::Play, "Start", "start the app and wait until it answers (.cove/up.sh)");
    pub const RESTART: Ctl = Ctl::new(Glyph::Refresh, "Restart", "stop it (.cove/down.sh), then start it again (.cove/up.sh)");
    pub const STOP: Ctl = Ctl::new(Glyph::Halt, "Stop", "stop the app (.cove/down.sh); the agents keep working");
    pub const BUILD: Ctl = Ctl::new(Glyph::Build, "Build", "compile or check it (.cove/build.sh); it never starts or stops the app");
    pub const LOGS: Ctl = Ctl::new(Glyph::Logs, "Logs", "the app's own output, and the last Build's");
    pub const JOB_LOG: Ctl = Ctl::new(Glyph::Logs, "View log", "what the running job prints");
    pub const LIVE: Ctl = Ctl::new(Glyph::Live, "Live reload", "on: the site reloads when its files change; off: only when you ask");
    pub const RELOAD_SITE: Ctl = Ctl::new(Glyph::Refresh, "Reload", "reload the site");
    pub const OPEN_OUT: Ctl = Ctl::new(Glyph::Open, "Open", "open in a new browser tab");
    pub const OWN_WINDOW: Ctl = Ctl::new(Glyph::PlayWindow, "Own window", "open the app in a window of its own, drawn by this computer's graphics card: for games and 3D. Record can take that window");
    pub const RECORD_APP: Ctl = Ctl::new(Glyph::Record, "Record the app's window", "record only the app's own window, at up to 60 frames a second, to ~/Videos/Cove; press the bar again to stop");
    pub const PUBLISH: Ctl = Ctl::new(Glyph::Upload, "Publish", "publish to Posit Connect Cloud, Posit's hosting outside ndexr");
    pub const COPY_ADDRESS: Ctl = Ctl::new(Glyph::Copy, "Copy address", "copy the site's address");
    pub const INTERRUPT: Ctl = Ctl::new(Glyph::Halt, "Interrupt", "interrupt · Esc");
    pub const FULLSCREEN: Ctl = Ctl::new(Glyph::Expand, "Full screen", "full screen (F11)");
    pub const SPACE: Ctl = Ctl::new(Glyph::Headset, "3D space", "work in 3D: every window round you, several projects at once");
    pub const RECORD: Ctl = Ctl::new(Glyph::Record, "Record", "record this window, with its sound, to a video in ~/Videos/Cove (the stack's FFmpeg)");
    pub const START_RECORDING: Ctl = Ctl::new(Glyph::Record, "Start recording", "record this window and the sound chosen below to ~/Videos/Cove; press the bar again to stop");
    #[cfg(target_os = "linux")]
    pub const GO_LIVE: Ctl = Ctl::new(Glyph::Broadcast, "Go live", "stream this window to YouTube, Twitch or your own server");
    #[cfg(target_os = "linux")]
    pub const HIDE_SCREEN: Ctl = Ctl::new(Glyph::EyeOff, "Hide screen", "viewers get a dark screen and silence, and the last 4 seconds never reach them");
    #[cfg(target_os = "linux")]
    pub const SHOW_SCREEN: Ctl = Ctl::new(Glyph::Eye, "Show screen", "viewers see this window and hear you again");
    pub const EXIT_FULLSCREEN: Ctl = Ctl::new(Glyph::Collapse, "Exit full screen", "exit full screen (F11)");
    // The Git window's diff (ui/ide/gitview).
    pub const DIFF_SPLIT: Ctl = Ctl::new(Glyph::Split, "Side by side", "the old file on the left, the new on the right");
    pub const DIFF_UNIFIED: Ctl = Ctl::new(Glyph::Unified, "Unified", "one column: removed lines, then the lines that took their place");
    pub const DIFF_INLINE: Ctl = Ctl::new(Glyph::Inline, "Inline", "an edited line as one line, its removed words struck through");
    pub const PREV_CHANGE: Ctl = Ctl::new(Glyph::ChevronUp, "Previous change", "the change before · Shift+F7 or Alt+↑");
    pub const NEXT_CHANGE: Ctl = Ctl::new(Glyph::ChevronDown, "Next change", "the change after · F7 or Alt+↓");
    pub const UNFOLD: Ctl = Ctl::new(Glyph::Unfold, "Every line", "show the unchanged lines too, or fold them again");
    pub const STAGE: Ctl = Ctl::new(Glyph::Plus, "Stage", "put it in the next version");
    pub const UNSTAGE: Ctl = Ctl::new(Glyph::Minus, "Unstage", "take it back out of the next version; the file keeps it");
    pub const REVERT: Ctl = Ctl::new(Glyph::Undo, "Revert", "take it out of the file");
    pub const COPY_PATCH: Ctl = Ctl::new(Glyph::Copy, "Copy patch", "the patch, to paste anywhere");
    pub const EXPORT_PATCH: Ctl = Ctl::new(Glyph::Download, "Export patch", "save the patch as a file");
    pub const APPLY_PATCH: Ctl = Ctl::new(Glyph::Upload, "Apply a patch", "paste or open a patch and apply it to the project's files");
    pub const NEW_FILE: Ctl = Ctl::new(Glyph::Plus, "New", "a new file or folder here");
    pub const UPLOAD: Ctl = Ctl::new(Glyph::Upload, "Upload", "copy files from this computer into this folder (or drop them on the window)");
    pub const GLIMPSE: Ctl = Ctl::new(Glyph::Copy, "Copy glimpse", "copy this folder's tree and every file's text (ndexr glimpse) - paste it into any chat");
    pub const HIDDEN_OFF: Ctl = Ctl::new(Glyph::EyeOff, "Show hidden files", "dotfiles (.gitignore, .env, .cove) and the folders .gitignore leaves out");
    pub const HIDDEN_ON: Ctl = Ctl::new(Glyph::Eye, "Hide hidden files", "hidden files are shown: put dotfiles and ignored folders away again");
    pub const NEW_TAB: Ctl = Ctl::new(Glyph::Plus, "New tab", "go to a project, or create one (Projects)");
    pub const NEW_PROJECT: Ctl = Ctl::new(Glyph::Plus, "New project", "create a project, or go to one (Projects)");
    pub const SITES_FOCUS: Ctl = Ctl::new(Glyph::Focus, "Focus", "the selected tab large, the others under it");
    pub const SITES_GRID: Ctl = Ctl::new(Glyph::Grid, "Grid", "every open tab the same size");
    pub const SITES_PREV: Ctl = Ctl::new(Glyph::Back, "Previous", "the open tab before this one");
    pub const SITES_NEXT: Ctl = Ctl::new(Glyph::Forward, "Next", "the open tab after this one");
    pub const PLAY_TABS: Ctl = Ctl::new(Glyph::Play, "Play", "step to the next open tab on a timer, as → does - right-click to choose how often");
    pub const PAUSE_TABS: Ctl = Ctl::new(Glyph::Pause, "Pause", "stop stepping through the tabs - right-click to choose how often");
    // The editor's bar (operator, 2026-12-04: "wrap run source etc those
    // should be icons and if you hover over they give you info, this should
    // be the same everywhere").
    pub const OUTLINE: Ctl = Ctl::new(Glyph::Outline, "Outline", "the file's functions, classes and sections · Ctrl+. · F12 goes to a definition");
    pub const VIM: Ctl = Ctl::new(Glyph::Vim, "Vim keys", "edit with vim's keys: Esc for normal mode, i to type · Alt+V");
    pub const WRAP: Ctl = Ctl::new(Glyph::Wrap, "Wrap lines", "wrap long lines to the pane's width, or stop · Alt+Z");
    pub const PAGE: Ctl = Ctl::new(Glyph::Split, "Side by side", "the page this document makes, beside its source, as you type · Alt+P");
    pub const RUN_APP: Ctl = Ctl::new(Glyph::Play, "Run App", "start the app and show it in App");
    pub const RESTART_APP: Ctl = Ctl::new(Glyph::Refresh, "Restart App", "stop the app and start it again, shown in App");
    pub const BUILD_RUN: Ctl = Ctl::new(Glyph::Play, "Build & Run", "build it with the stack's compiler and run it in the Terminal · Ctrl+Shift+Enter");
    // The agent's message bar.
    pub const RECAP: Ctl = Ctl::new(Glyph::Logs, "Recap", "a summary of what happened, for this site or, in Exec, all your sites - pick how far back");
    pub const RUN_NOW: Ctl = Ctl::new(Glyph::Forward, "Run now", "start it now as its own run, beside the one going · Ctrl+Enter");
    pub const QUEUE: Ctl = Ctl::new(Glyph::Clock, "Queue", "wait for the run going to end, then send · Ctrl+Enter");
    pub const NEW_THREAD: Ctl = Ctl::new(Glyph::Plus, "New thread", "start a thread that knows nothing of this one; this one is kept under Threads · off while a run is going");
    pub const THREADS: Ctl = Ctl::new(Glyph::Clock, "Threads", "the threads kept for this site: read an old one or carry it into a new one");
    pub const FOLD_MESSAGE: Ctl = Ctl::new(Glyph::ChevronUp, "Fold to one line", "fold the message panel to one line");
    pub const HIDE_THREAD: Ctl = Ctl::new(Glyph::ThreadHide, "Hide thread", "only this panel: who it goes to and your message - the replies put away");
    pub const SHOW_THREAD: Ctl = Ctl::new(Glyph::ThreadShow, "Show thread", "the replies and what it works from, back above");
    // The top bar: where keys and connections are kept and changed
    // (operator, 2026-12-04: "need to be able to update them in an obvious place").
    pub const CREDENTIALS: Ctl = Ctl::new(Glyph::Key, "Credentials", "credentials and connections: Claude, OpenAI, Amazon Bedrock, AWS and Posit Connect Cloud - see, change or remove them");
    pub const VERSIONS: Ctl = Ctl::new(Glyph::Undo, "Versions", "every saved version of this project: see what changed, restore one");
}

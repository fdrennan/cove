//! Sites: the open tabs side by side (operator, 2026-11-27: "for each domain
//! tab we have ... Sites will show what is currently selected in the tabs
//! (though the user could search for the others) - Sites could become what
//! the agents.ndexr.io site was but written and improved in rust here").
//!
//! agents.ndexr.io was a wall of "lenses" onto the platform's sites: each
//! tile one site, seen through one lens - its agent, its live page, its
//! terminal - in one-at-a-time or grid mode, each tile's lens its own. Here
//! the tiles are the person's open tabs, the selected one first, and each
//! has its own lens:
//!   Site    the live page (a frame laid over the tile in a browser; frames.rs)
//!   Agent   the site's thread - what was asked, what came back, whether it
//!           is working - and a box to give it the next turn
//!   Logs    the app's log, .cove/run/app.log
//! Focus shows the selected site large and the rest under it; Grid shows
//! them all the same size. Search reaches every site, and a result opens as
//! a tab. Each tile asks for its own data, only for the lens it shows.
//! The full list - access, sharing, deleting - is the All sites view (app.rs
//! connect_view), unchanged.

use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Color32, RichText, Sense};

use crate::api::{AgentTurn, AppStatus, DomainInfo, FileText, Query};
use crate::backend::Backend;
use crate::ui::kit::theme;

#[cfg(target_arch = "wasm32")]
mod frames;
pub(crate) mod layout;

use layout::{Arrange, Layout};

type Slot<T> = Arc<Mutex<Option<T>>>;

#[derive(Clone, Copy, PartialEq, Eq, Default)]
pub enum Lens {
    #[default]
    Site,
    Agent,
    Logs,
}

impl Lens {
    const ALL: [Lens; 3] = [Lens::Site, Lens::Agent, Lens::Logs];
    fn word(self) -> &'static str {
        match self {
            Lens::Site => "Site",
            Lens::Agent => "Agent",
            Lens::Logs => "Logs",
        }
    }
    fn tip(self) -> &'static str {
        match self {
            Lens::Site => "the live page",
            Lens::Agent => "the site's agent: its thread, and a turn to give it",
            Lens::Logs => "the app's log (.cove/run/app.log)",
        }
    }
}

/// What one tile knows about its site, each asked on its own clock.
#[derive(Default)]
struct Tile {
    status: Slot<Result<AppStatus, String>>,
    turns: Slot<Result<Vec<AgentTurn>, String>>,
    log: Slot<Result<FileText, String>>,
    sent: Slot<Result<String, String>>,
    asked: HashMap<&'static str, f64>,
    prompt: String,
}

/// What the wall asks of the IDE: make a site the selected tab (open it as
/// one when it is not).
pub enum WallAct {
    Select(String),
    /// A site's tab closed with its ×, as in the project tabs.
    Close(String),
}

#[derive(Default)]
pub struct SitesWall {
    /// Every site, as a list (app.rs connect_view), instead of the open tabs.
    pub all: bool,
    grid: bool,
    /// The windows, as Cove's tabs have them (layout.rs): read from egui's
    /// saved memory on first use and written back on every change.
    layout: Option<Layout>,
    /// A site being dragged to another window.
    drag: Option<String>,
    /// A site or a border is moving: the pages step aside (a page under the
    /// pointer would take the drag).
    moving: bool,
    /// How small each page is drawn: it lays out as if its tile were 1/zoom
    /// as big, then is scaled to fit, so a tile shows the page and not only its
    /// header (operator, 2026-11-27: "we are losing out on so much information
    /// by depriving the embedded sites a way to show their stuff"). None: 67%.
    zoom: Option<f32>,
    lens: HashMap<String, Lens>,
    tiles: HashMap<String, Tile>,
    pub find: String,
    /// A preset asked for from the bar or the View ⋯, laid out next frame.
    arrange: Option<Arrange>,
    /// This frame's pages are still previews (a phone's Grid): a drag over
    /// one scrolls the wall, a tap opens it in Focus.
    preview: bool,
}

impl SitesWall {
    /// The two views' switch, above either: Open tabs (this wall) or All sites.
    pub fn switch(&mut self, ui: &mut egui::Ui, open: usize) {
        let items = [
            (format!("Open tabs · {open}"), "the sites open as tabs, each through its own lens".to_owned(), !self.all, true),
            ("All sites".to_owned(), "every site you may open: search, access, sharing".to_owned(), self.all, true),
        ];
        if let Some(i) = ui.horizontal(|ui| crate::ui::agent::segmented(ui, true, &items)).inner {
            self.all = i == 1;
        }
    }

    /// The View ⋯: tiles across, how small each page is drawn, and the
    /// tiles' height - one click each, every choice in sight.
    fn view_menu(&mut self, ui: &mut egui::Ui) {
        let line = |ui: &mut egui::Ui, word: &str, items: &[(String, String, bool, bool)]| -> Option<usize> {
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(58.0, 28.0), Sense::hover());
                ui.painter().text(r.left_center(), egui::Align2::LEFT_CENTER, word, egui::FontId::proportional(13.0), theme::text_strong());
                crate::ui::agent::segmented(ui, false, items)
            })
            .inner
        };
        let it = |w: String, tip: &str, on: bool| (w, tip.to_owned(), on, true);
        let ways = [("Focus", "the selected site large, the others stacked beside it"), ("Grid", "every site its own window, evenly"), ("One window", "every site a tab of one window")];
        let wi: Vec<_> = ways.iter().map(|(w, t)| it((*w).to_owned(), t, false)).collect();
        if let Some(i) = line(ui, "Arrange", &wi) {
            self.arrange = Some([Arrange::Focus, Arrange::Grid, Arrange::Tabs][i]);
        }
        let zoom = self.zoom.unwrap_or(0.67);
        let zs = [1.0f32, 0.8, 0.67, 0.5, 0.4];
        let zi: Vec<_> = zs.iter().map(|z| it(format!("{:.0}%", z * 100.0), "each page drawn at this size, so more of it fits its tile", (zoom - z).abs() < 0.01)).collect();
        if let Some(i) = line(ui, "Zoom", &zi) {
            self.zoom = Some(zs[i]);
        }
        ui.add_space(4.0);
        ui.label(RichText::new("Drag a site's name onto another window to put them together, or onto a window's edge for a column or a window of its own. Drag the borders to size them; double-click one to even them out.").size(12.5).color(theme::text()));
    }

    /// The wall. `open`: the open tabs, in order, as DomainInfo (a tab with
    /// none - not one of this person's sites yet - shows by name);
    /// `active`: the selected tab; `every`: every site, for the search.
    /// `paused`: the open sites whose live reload is paused (their tabs show ⏸).
    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, open: &[(String, Option<DomainInfo>)], active: Option<&str>, every: &[DomainInfo], paused: &[String]) -> Option<WallAct> {
        let mut act = None;
        let now = ctx.input(|i| i.time);
        // One bar for every screen (operator, 2026-11-29: "improve the views
        // for sites, it feels basic and not very sleek"): where you are and
        // the search on the left; Focus, Grid and the View ⋯ (across, zoom,
        // height) on the right, through the bar kit like every bar in Cove.
        // The ⋯ opens over the pages: they step aside while a menu is over
        // them (site(), `covered`). A phone has the same bar, words dropped.
        // Its states read by shape and weight, not colour: the operator is
        // colour blind.
        {
            use crate::ui::kit::bar::{self, Weight};
            use crate::ui::kit::icons::ctl;
            let mut tb = bar::Toolbar::new(ui, theme::bg());
            {
                let r = tb.right();
                bar::more(r, "tiles across, page zoom and tile height", |ui| self.view_menu(ui));
                // On a computer the two are presets of the windows below:
                // they lay the sites out, and the person moves them on from there.
                if bar::toggle(r, &ctl::SITES_GRID, self.grid, Weight::Secondary).clicked() {
                    self.grid = true;
                    self.arrange = Some(Arrange::Grid);
                }
                if bar::toggle(r, &ctl::SITES_FOCUS, !self.grid, Weight::Secondary).clicked() {
                    self.grid = false;
                    self.arrange = Some(Arrange::Focus);
                }
            }
            let mut l = tb.left();
            let narrow = bar::metrics(ctx).narrow;
            let tabs = [(if narrow { format!("Tabs · {}", open.len()) } else { format!("Open tabs · {}", open.len()) }, false), (if narrow { "All".to_owned() } else { "All sites".to_owned() }, true)];
            for (label, all) in tabs {
                let (resp, _) = theme::tab(&mut l, &label, self.all == all, None, false);
                if resp.on_hover_text(if all { "every site you may open: search, access, sharing" } else { "the sites open as tabs, each through its own lens" }).clicked() {
                    self.all = all;
                }
            }
            l.add_space(10.0);
            let (g, _) = l.allocate_exact_size(egui::vec2(16.0, 16.0), Sense::hover());
            crate::ui::kit::icons::paint(l.painter(), g, crate::ui::kit::icons::Glyph::Search, theme::muted());
            let w = (l.available_width() - 8.0).clamp(120.0, 360.0);
            l.add(egui::TextEdit::singleline(&mut self.find).hint_text("Search every site").desired_width(w).frame(egui::Frame::NONE).margin(egui::vec2(4.0, 4.0)));
        }
        let find = self.find.trim().to_lowercase();
        if !find.is_empty() {
            let hits: Vec<&DomainInfo> = every.iter().filter(|d| [&d.host, &d.title, &d.owner].iter().any(|t| t.to_lowercase().contains(&find))).take(8).collect();
            egui::Frame::new().fill(theme::surface()).stroke(egui::Stroke::new(1.0, theme::pane_brd())).corner_radius(8).inner_margin(8.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                if hits.is_empty() {
                    ui.label(RichText::new(format!("No site matches \"{}\".", self.find.trim())).size(13.0).color(theme::text()));
                }
                for d in hits {
                    let is_open = open.iter().any(|(h, _)| *h == d.host);
                    ui.horizontal(|ui| {
                        crate::ui::kit::frameworks::icon(ui, &d.framework, 16.0);
                        ui.label(RichText::new(&d.host).monospace().size(13.0).color(theme::text_strong()));
                        if !d.owner.is_empty() && d.path.is_empty() {
                            ui.label(RichText::new(format!("· {}", d.owner)).size(12.5).color(theme::text()));
                        }
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.button(if is_open { "Select" } else { "Open as a tab" }).clicked() {
                                act = Some(WallAct::Select(d.host.clone()));
                                self.find.clear();
                            }
                        });
                    });
                }
            });
        }
        ui.add_space(8.0);
        if open.is_empty() {
            theme::empty(ui, "No tabs are open", "Search above, or open a project from Workspace, and it shows here.");
            return act;
        }
        // The selected tab first, the rest in tab order.
        let mut order: Vec<&(String, Option<DomainInfo>)> = open.iter().collect();
        if let Some(a) = active {
            order.sort_by_key(|(h, _)| h != a);
        }
        let area = ui.available_rect_before_wrap();
        let gap = 12.0;
        let phone = area.width() < 700.0;
        // A phone (operator, 2026-11-30, IMG_9036: "hard to scroll page vs
        // pages"): every site was a screen tall in one scrolling wall, so a
        // drag always scrolled the page under the finger and never reached the
        // next site. Focus shows one site, with Previous and Next to move
        // between them; Grid shows still previews the wall scrolls over.
        self.preview = phone && self.grid;
        if phone && !self.grid {
            let n = open.len();
            let i = active.and_then(|a| open.iter().position(|(h, _)| h == a)).unwrap_or(0);
            {
                use crate::ui::kit::bar::{self, Weight};
                use crate::ui::kit::icons::ctl;
                let mut tb = bar::Toolbar::new(ui, theme::bg());
                {
                    let r = tb.right();
                    if bar::button_if(r, i + 1 < n, &ctl::SITES_NEXT, Weight::Primary).clicked() {
                        act = Some(WallAct::Select(open[i + 1].0.clone()));
                    }
                    if bar::button_if(r, i > 0, &ctl::SITES_PREV, Weight::Secondary).clicked() {
                        act = Some(WallAct::Select(open[i - 1].0.clone()));
                    }
                }
                let mut l = tb.left();
                l.label(RichText::new(format!("{} of {n}", i + 1)).font(theme::display(14.0)).color(theme::text_strong()));
            }
            ui.add_space(4.0);
            let area = ui.available_rect_before_wrap();
            let (r, _) = ui.allocate_exact_size(egui::vec2(area.width(), (area.height() - 4.0).max(240.0)), Sense::hover());
            let (host, d) = &open[i];
            let clip = ui.clip_rect();
            if let Some(a) = self.tile(ui, ctx, backend, r, clip, host, d.as_ref(), true, now) {
                act = Some(a);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(1000));
            return act;
        }
        if phone {
            // A phone's Grid: still previews down one scrolling column.
            egui::ScrollArea::vertical().id_salt("sites-wall").auto_shrink([false, false]).show(ui, |ui| {
                let clip = ui.clip_rect();
                let w = ui.available_width();
                for (host, d) in &order {
                    let (r, _) = ui.allocate_exact_size(egui::vec2(w, 300.0), Sense::hover());
                    if let Some(a) = self.tile(ui, ctx, backend, r, clip, host, d.as_ref(), Some(host.as_str()) == active, now) {
                        act = Some(a);
                    }
                    ui.add_space(gap);
                }
            });
        } else if let Some(a) = self.windows(ui, ctx, backend, open, active, now, paused) {
            act = Some(a);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(1000));
        act
    }

    /// The wall on a computer: the open sites in windows, laid out and moved
    /// as Cove's tabs are (layout.rs). A window with more than one site has
    /// a strip of their names over it; any site's name drags it; the borders
    /// drag, and a double-click evens them.
    fn windows(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, open: &[(String, Option<DomainInfo>)], active: Option<&str>, now: f64, paused: &[String]) -> Option<WallAct> {
        let mut act = None;
        let key = egui::Id::new("sites-layout");
        let hosts: Vec<String> = open.iter().map(|(h, _)| h.clone()).collect();
        let mut g = match self.layout.take() {
            Some(g) => g,
            None => ctx.data_mut(|d| d.get_persisted::<Layout>(key)).unwrap_or_default(),
        };
        let before = g.clone();
        if let Some(how) = self.arrange.take() {
            g = Layout::arranged(&hosts, active, how);
        }
        g.sync(&hosts, active);
        if let Some(a) = active {
            g.bring(a);
        }
        let area = ui.available_rect_before_wrap();
        ui.allocate_rect(area, Sense::hover());
        const GAP: f32 = 10.0;
        const STRIP: f32 = 30.0;
        let (wins, gaps) = g.rects(area, GAP);
        let mut strips = Vec::new();
        let clip = ui.clip_rect();
        for &(at, r) in &wins {
            let Some(w) = g.win(at).cloned() else { continue };
            let shown = w.shown().unwrap_or_default().to_owned();
            let mut tile_r = r;
            if w.sites.len() > 1 {
                // The window's sites as tabs; the one shown in bold with a bar under it.
                let sr = egui::Rect::from_min_size(r.min, egui::vec2(r.width(), STRIP));
                strips.push((at, sr));
                tile_r = egui::Rect::from_min_max(egui::pos2(r.left(), sr.bottom()), r.max);
                // Drawn as the project tabs are (operator, 2026-12-16: "multi
                // site tabs should look similar to domain tabs"): the bar's
                // ground, each site's mark and name, the one shown joined to
                // the window under it with a bar along its top, × to close.
                ui.painter().rect_filled(sr, egui::CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, theme::ground());
                let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(sr).layout(egui::Layout::left_to_right(egui::Align::Max)).id_salt(("sites-strip", at)));
                sui.set_clip_rect(sr.intersect(clip));
                sui.spacing_mut().item_spacing.x = 6.0;
                // Room for the first tab's left flare.
                sui.add_space(6.0);
                for h in &w.sites {
                    let d = open.iter().find(|(o, _)| o == h).and_then(|(_, d)| d.as_ref());
                    let paused = paused.contains(h);
                    let tw = crate::ui::ide::tab_width(&sui, h, paused).min((sr.width() - 12.0).max(80.0));
                    let r = crate::ui::ide::project_tab(&mut sui, h, d, *h == shown, false, paused, 0, tw, false);
                    if r.close {
                        act = Some(WallAct::Close(h.clone()));
                        continue;
                    }
                    let resp = r.resp;
                    if resp.drag_started() {
                        self.drag = Some(h.clone());
                    }
                    if resp.middle_clicked() {
                        act = Some(WallAct::Close(h.clone()));
                    } else if resp.on_hover_text(format!("{h} - click to show it here, drag it to another window or a window's edge · middle-click: close")).clicked() {
                        g.bring(h);
                        act = Some(WallAct::Select(h.clone()));
                    }
                }
            }
            let d = open.iter().find(|(h, _)| *h == shown).and_then(|(_, d)| d.as_ref());
            if let Some(a) = self.tile(ui, ctx, backend, tile_r, clip, &shown, d, Some(shown.as_str()) == active, now) {
                act = Some(a);
            }
        }
        // The borders, after the windows so they win the pointer at their edges.
        let mut splitting = false;
        for (gap_r, upright, c, i) in gaps {
            let id = egui::Id::new(("sites-split", upright, c, i));
            let handle = ui.interact(gap_r.expand2(if upright { egui::vec2(4.0, 0.0) } else { egui::vec2(0.0, 4.0) }), id, Sense::click_and_drag());
            let lit = handle.hovered() || handle.dragged();
            if lit {
                ctx.set_cursor_icon(if upright { egui::CursorIcon::ResizeHorizontal } else { egui::CursorIcon::ResizeVertical });
            }
            if handle.dragged() {
                splitting = true;
                if let Some(p) = ctx.pointer_interact_pos() {
                    g.split_to(area, GAP, upright, c, i, p);
                }
            }
            if handle.double_clicked() {
                g.split_even(upright, c);
            }
            // A grip in the middle of every border: something to take hold of.
            let bar = if upright { egui::vec2(3.0, 36.0) } else { egui::vec2(36.0, 3.0) };
            ui.painter().rect_filled(egui::Rect::from_center_size(gap_r.center(), bar), 1.5, if lit { theme::primary() } else { theme::pane_brd() });
        }
        // A site being dragged: the layout it would make, drawn over the
        // windows, and the move once it is let go (Esc leaves it).
        if let Some(h) = self.drag.clone() {
            ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
            let p = ctx.pointer_latest_pos().filter(|p| area.contains(*p));
            let target = p.and_then(|p| g.drop_at(&h, &wins, &strips, p));
            if let (Some(p), Some(d)) = (p, target) {
                let after = g.dropped(&h, d);
                let painter = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("sites-drop")));
                let (rs, _) = after.rects(area, GAP);
                let lands = after.find(&h);
                for (at, r) in rs {
                    let r = r.shrink(1.0);
                    if Some(at) == lands {
                        painter.rect_filled(r, 12.0, theme::primary().gamma_multiply(0.16));
                        painter.rect_stroke(r, 12.0, egui::Stroke::new(2.0, theme::primary()), egui::StrokeKind::Inside);
                    } else {
                        painter.rect_stroke(r, 12.0, egui::Stroke::new(1.0, theme::primary().gamma_multiply(0.35)), egui::StrokeKind::Inside);
                    }
                }
                // What happens, in words: the operator is colour blind.
                let what = match d {
                    crate::ui::ide::dock::Drop::Join(..) => format!("{h} · into this window"),
                    crate::ui::ide::dock::Drop::Col(_) => format!("{h} · new column"),
                    crate::ui::ide::dock::Drop::Row(..) => format!("{h} · new window"),
                };
                let gl = painter.layout_no_wrap(what, egui::FontId::proportional(12.5), theme::text_strong());
                let size = gl.size() + egui::vec2(16.0, 8.0);
                let at = egui::pos2((p.x + 12.0).min(area.right() - size.x), if p.y + 10.0 + size.y > area.bottom() { p.y - 10.0 - size.y } else { p.y + 10.0 });
                let b = egui::Rect::from_min_size(at, size);
                painter.rect_filled(b, 4.0, theme::surface_hi());
                painter.rect_stroke(b, 4.0, egui::Stroke::new(1.0, theme::text_strong()), egui::StrokeKind::Inside);
                painter.galley(b.min + egui::vec2(8.0, 4.0), gl, theme::text_strong());
            }
            if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
                self.drag = None;
            } else if !ctx.input(|i| i.pointer.any_down()) {
                if let Some(d) = target {
                    g = g.dropped(&h, d);
                    act = Some(WallAct::Select(h.clone()));
                }
                self.drag = None;
            }
            ctx.request_repaint();
        }
        self.moving = splitting || self.drag.is_some();
        if g != before {
            ctx.data_mut(|d| d.insert_persisted(key, g.clone()));
        }
        self.layout = Some(g);
        act
    }

    /// One site's tile at `r`: its bar (state, name, lens) and what its lens shows.
    #[allow(clippy::too_many_arguments)]
    fn tile(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, r: egui::Rect, clip: egui::Rect, host: &str, d: Option<&DomainInfo>, selected: bool, now: f64) -> Option<WallAct> {
        let mut act = None;
        let lens = *self.lens.entry(host.to_owned()).or_default();
        let zoom = self.zoom.unwrap_or(0.67);
        let t = self.tiles.entry(host.to_owned()).or_default();
        // Its state, every 15 s, whatever the lens: the light in its bar.
        if let Some(d) = d {
            ask(t, "status", 15.0, now, backend, ctx, Query::AppStatus { host: d.host.clone() }, |t| t.status.clone());
        }
        let p = ui.painter().with_clip_rect(clip);
        // A card: its head in the pane-header ink, rounded with it. Selected:
        // a heavier, lighter outline and the word - never a tint alone (the
        // operator is colour blind).
        const R: u8 = 12;
        p.rect_filled(r, R, theme::bg());
        let bar_h = if crate::ui::kit::device::coarse() { 46.0 } else { 36.0 };
        let bar = egui::Rect::from_min_size(r.min, egui::vec2(r.width(), bar_h));
        p.rect_filled(bar, egui::CornerRadius { nw: R, ne: R, sw: 0, se: 0 }, theme::pane_hdr());
        p.hline(r.x_range(), bar.bottom(), egui::Stroke::new(1.0, theme::pane_brd()));
        p.rect_stroke(r, R, if selected { egui::Stroke::new(2.5, theme::text_strong()) } else { egui::Stroke::new(1.0, theme::pane_brd()) }, egui::StrokeKind::Inside);
        let body = egui::Rect::from_min_max(egui::pos2(r.left() + 1.0, bar.bottom()), r.max - egui::vec2(1.0, 1.0));
        let running = t.status.lock().unwrap().as_ref().and_then(|s| s.as_ref().ok()).map(|s| s.running);
        // The right of the head first, so the name gets what is left: the
        // lenses as tabs (bold and a bar under the one shown), then Open.
        let tabs_w = 200.0f32.min(bar.width() * 0.55);
        let sr = egui::Rect::from_min_max(egui::pos2(bar.right() - tabs_w - 10.0, bar.top()), egui::pos2(bar.right() - 6.0, bar.bottom()));
        let mut sui = ui.new_child(egui::UiBuilder::new().max_rect(sr).layout(egui::Layout::left_to_right(egui::Align::Center).with_main_align(egui::Align::Max)).id_salt(("tile-lens", host)));
        sui.set_clip_rect(sr.intersect(clip));
        sui.spacing_mut().item_spacing.x = 0.0;
        for l in Lens::ALL {
            let usable = d.is_some() || l == Lens::Site;
            let (resp, _) = theme::tab(&mut sui, l.word(), l == lens, None, false);
            if resp.on_hover_text(if usable { l.tip() } else { "its owner's: not shown here" }).clicked() && usable {
                self.lens.insert(host.to_owned(), l);
            }
        }
        sui.add_space(4.0);
        if crate::ui::kit::bar::glyph(&mut sui, crate::ui::kit::icons::Glyph::Open, &format!("open {host} in a new browser tab"), true).clicked() {
            let url = site_url(backend, t, host);
            crate::ui::kit::links::new_tab(ctx, url);
        }
        let name_r = egui::Rect::from_min_max(bar.min + egui::vec2(12.0, 0.0), egui::pos2(sr.left() - 8.0, bar.bottom()));
        let mut bui = ui.new_child(egui::UiBuilder::new().max_rect(name_r).layout(egui::Layout::left_to_right(egui::Align::Center)).id_salt(("tile-bar", host)));
        bui.set_clip_rect(name_r.intersect(clip));
        bui.spacing_mut().item_spacing.x = 6.0;
        if let Some(d) = d {
            crate::ui::kit::frameworks::icon(&mut bui, &d.framework, 16.0);
        }
        let name = bui.add(egui::Label::new(RichText::new(host).font(theme::display(14.0)).color(theme::text_strong())).truncate().sense(Sense::click_and_drag()));
        // The name is the handle: drag it to another window or an edge (layout.rs).
        if name.drag_started() && !self.preview {
            self.drag = Some(host.to_owned());
        }
        if name.hovered() && !self.preview {
            ctx.set_cursor_icon(egui::CursorIcon::Grab);
        }
        if selected {
            theme::selected_bar(&bui.painter().with_clip_rect(clip), name.rect.expand2(egui::vec2(0.0, 4.0)));
        }
        if name.on_hover_text(if selected { format!("{host} is the selected tab - drag its name to move it") } else { format!("make {host} the selected tab - drag its name to move it") }).clicked() && !selected {
            act = Some(WallAct::Select(host.to_owned()));
        }
        // Its state as a word, a filled dot for running and a ring for
        // stopped: readable without telling green from grey.
        let state = match running {
            Some(true) => Some((true, "running")),
            Some(false) => Some((false, "stopped")),
            None => None,
        };
        if let Some((on, word)) = state {
            if bui.available_width() > 70.0 {
                let g = bui.painter().layout_no_wrap(word.to_owned(), egui::FontId::proportional(12.0), theme::text());
                let (cr, _) = bui.allocate_exact_size(egui::vec2(g.size().x + 26.0, 20.0), Sense::hover());
                let cp = bui.painter().with_clip_rect(clip);
                cp.rect_filled(cr, 10.0, theme::lift(theme::surface_hi(), 0.04));
                let c = cr.left_center() + egui::vec2(10.0, 0.0);
                if on {
                    cp.circle_filled(c, 4.0, theme::ok());
                } else {
                    cp.circle_stroke(c, 3.5, egui::Stroke::new(1.5, theme::muted()));
                }
                cp.galley(egui::pos2(cr.left() + 19.0, cr.center().y - g.size().y / 2.0), g, theme::text());
            }
        }
        let t = self.tiles.get_mut(host).expect("made above");
        let mut cui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(10.0)).layout(egui::Layout::top_down(egui::Align::Min)).id_salt(("tile-body", host)));
        cui.set_clip_rect(body.intersect(clip));
        match (lens, d) {
            // While a site or a border moves, the pages step aside: a page
            // under the pointer would take the drag from the wall.
            (Lens::Site, _) if self.moving => {
                cui.label(RichText::new("Moving…").size(13.0).color(theme::text()));
            }
            (Lens::Site, _) => {
                site(&mut cui, ctx, backend, t, body, clip, host, zoom, self.preview);
                // The preview takes no touches: a tap on it reaches here.
                if self.preview && ui.interact(body.intersect(clip), egui::Id::new(("tile-preview", host)), Sense::click()).clicked() {
                    self.grid = false;
                    act = Some(WallAct::Select(host.to_owned()));
                }
            }
            (Lens::Agent, Some(d)) => agent(&mut cui, ctx, backend, t, d, now),
            (Lens::Logs, Some(d)) => logs(&mut cui, ctx, backend, t, d, now),
            (_, None) => {
                cui.label(RichText::new("Not one of your sites here: its agent and log are its owner's.").size(13.0).color(theme::text()));
            }
        }
        act
    }
}

/// Ask `q` again when `every` seconds have gone since the last time.
fn ask<T: serde::de::DeserializeOwned + Send + 'static>(t: &mut Tile, key: &'static str, every: f64, now: f64, backend: &Backend, ctx: &egui::Context, q: Query, slot: impl Fn(&Tile) -> Slot<Result<T, String>>) {
    if t.asked.get(key).is_some_and(|at| now - at < every) {
        return;
    }
    t.asked.insert(key, now);
    let s = slot(t);
    backend.query(q, ctx, move |r: Result<T, String>| {
        *s.lock().unwrap() = Some(r);
    });
}

/// Where a tile's page is: where this Cove serves the running app, else
/// the site's own address as a tile (`?pane=1`).
fn site_url(backend: &Backend, t: &Tile, host: &str) -> String {
    let seen = t.status.lock().unwrap().as_ref().and_then(|s| s.as_ref().ok()).map(|s| s.seen_at.clone()).unwrap_or_default();
    // ?pane=1: a platform page drops its navbar, operator bar and footer as a
    // tile (src/r/shell/shell.r). Without it riemann, linkedin and reddit
    // spent half their tile on CPU, REQUEST and Deploy (2026-11-27).
    if seen.is_empty() { format!("https://{host}/?pane=1") } else { backend.viewer_url(&seen) }
}

/// The live page: where the app is seen when it runs through this Cove, else
/// its own address. In a browser a frame over the tile, kept loaded while
/// the tile is on screen; the desktop app opens it in the browser.
#[allow(unused_variables)]
fn site(ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, t: &Tile, body: egui::Rect, clip: egui::Rect, host: &str, zoom: f32, still: bool) {
    let url = site_url(backend, t, host);
    #[cfg(target_arch = "wasm32")]
    {
        // This Cove itself is never framed in itself.
        let here = web_sys::window().and_then(|w| w.location().host().ok()).unwrap_or_default();
        if here == host {
            ui.label(RichText::new(format!("{host} is this Cove: its page is the one you are in.")).size(13.0).color(theme::text()));
            return;
        }
        // Shown whenever any of it is on screen, at its full size, with what
        // lies outside the scroll cut away (frames.rs clip-path) - not only
        // once the whole tile was (operator, 2026-11-27: "scrolling shouldnt be
        // required in order to display a page when 95% of it is visible").
        let seen = body.intersect(clip);
        // A page never covers a menu, a dropdown or a tooltip, however small:
        // it steps aside while one lies over its tile.
        let covered = ctx.memory(|m| m.areas().visible_layer_ids().iter().any(|l| l.order >= egui::Order::Foreground && m.area_rect(l.id).is_some_and(|r| r.intersects(seen))));
        if seen.height() > 24.0 && seen.width() > 24.0 && !covered {
            frames::place(ctx, host, body, seen, &url, zoom, still);
        }
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        ui.label(RichText::new(&url).monospace().size(12.5).color(theme::text()));
        ui.add_space(6.0);
        if ui.button("Open in the browser ↗").clicked() {
            crate::ui::kit::links::new_tab(ctx, url);
        }
    }
}

/// The site's agent: its last turns - what was asked, what it said, the
/// tools it used - and a box to give it the next one. Asked every 8 s, every
/// 3 s while a turn is going.
fn agent(ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, t: &mut Tile, d: &DomainInfo, now: f64) {
    let busy = t.turns.lock().unwrap().as_ref().and_then(|r| r.as_ref().ok()).and_then(|v| v.last()).is_some_and(|x| !x.done);
    ask(t, "turns", if busy { 3.0 } else { 8.0 }, now, backend, ctx, Query::AgentHistory { domain: d.host.clone() }, |t| t.turns.clone());
    // The box first, at the top: the turns scroll under it.
    let mut send = false;
    ui.horizontal(|ui| {
        let w = (ui.available_width() - 70.0).max(80.0);
        let r = ui.add(egui::TextEdit::singleline(&mut t.prompt).hint_text(format!("Ask {}'s agent", crate::ui::ide::tabs::Tabs::short(&d.host))).desired_width(w));
        send = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        send |= ui.add_enabled(!t.prompt.trim().is_empty(), egui::Button::new("Send")).clicked();
    });
    if send && !t.prompt.trim().is_empty() {
        let prompt = std::mem::take(&mut t.prompt);
        let sent = t.sent.clone();
        backend.query(
            Query::AgentRun { domain: d.host.clone(), prompt, model: crate::ui::agent::default_model(), cwd: Some(d.path.clone()).filter(|p| !p.is_empty()), mode: None, fresh: false },
            ctx,
            move |r: Result<String, String>| {
                *sent.lock().unwrap() = Some(r);
            },
        );
        // The new turn in the thread at the next look.
        t.asked.remove("turns");
    }
    if let Some(Err(e)) = t.sent.lock().unwrap().clone() {
        ui.add(egui::Label::new(RichText::new(e).size(12.5).color(theme::warn())).wrap());
    }
    ui.add_space(6.0);
    match t.turns.lock().unwrap().clone() {
        None => {
            ui.add(crate::ui::kit::spinner::Spinner::new());
        }
        Some(Err(e)) => {
            ui.add(egui::Label::new(RichText::new(e).size(12.5).color(theme::warn())).wrap());
        }
        Some(Ok(v)) if v.is_empty() => {
            ui.label(RichText::new("No turns yet. Ask it something above.").size(13.0).color(theme::text()));
        }
        Some(Ok(v)) => {
            egui::ScrollArea::vertical().id_salt(("tile-turns", &d.host)).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                for turn in v.iter().rev().take(4).rev() {
                    turn_view(ui, turn);
                    ui.add_space(8.0);
                }
            });
        }
    }
}

fn turn_view(ui: &mut egui::Ui, turn: &AgentTurn) {
    ui.add(egui::Label::new(RichText::new(format!("› {}", one_line(crate::ui::agent::shown_prompt(&turn.prompt), 200))).size(13.0).color(theme::text_strong())).wrap());
    let tools = turn.events.iter().filter(|e| e.kind == "tool").count();
    let said: Vec<&str> = turn.events.iter().filter(|e| e.kind == "text").map(|e| e.text.as_str()).collect();
    let errs: Vec<&str> = turn.events.iter().filter(|e| e.kind == "error").map(|e| e.text.as_str()).collect();
    if let Some(last) = said.last() {
        ui.add(egui::Label::new(RichText::new(one_line(last, 600)).size(12.5).color(theme::text())).wrap());
    }
    for e in errs.iter().rev().take(1) {
        ui.add(egui::Label::new(RichText::new(one_line(e, 300)).size(12.5).color(theme::warn())).wrap());
    }
    let mut meta = Vec::new();
    if tools > 0 {
        meta.push(format!("{tools} step{}", if tools == 1 { "" } else { "s" }));
    }
    if !turn.done {
        meta.push("working…".to_owned());
    }
    if !meta.is_empty() {
        ui.label(RichText::new(meta.join(" · ")).size(12.0).color(if turn.done { theme::text() } else { theme::primary() }));
    }
}

/// The app's log, its last lines, asked every 4 s.
fn logs(ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, t: &mut Tile, d: &DomainInfo, now: f64) {
    if d.path.is_empty() {
        ui.label(RichText::new("No folder here to read a log from.").size(13.0).color(theme::text()));
        return;
    }
    ask(t, "log", 4.0, now, backend, ctx, Query::AppLog { path: d.path.clone(), build: false }, |t| t.log.clone());
    match t.log.lock().unwrap().clone() {
        None => {
            ui.add(crate::ui::kit::spinner::Spinner::new());
        }
        Some(Err(e)) => {
            ui.add(egui::Label::new(RichText::new(e).size(12.5).color(theme::warn())).wrap());
        }
        Some(Ok(f)) if f.text.trim().is_empty() => {
            ui.label(RichText::new("The log is empty: the app has not been started here.").size(13.0).color(theme::text()));
        }
        Some(Ok(f)) => {
            let lines: Vec<&str> = f.text.lines().collect();
            let tail = lines[lines.len().saturating_sub(200)..].join("\n");
            egui::ScrollArea::both().id_salt(("tile-log", &d.host)).stick_to_bottom(true).auto_shrink([false, false]).show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(tail).monospace().size(11.5).color(line_color(&f.text))).extend());
            });
        }
    }
}

/// The log's colour: red when its last lines hold an error.
fn line_color(text: &str) -> Color32 {
    let tail: String = text.lines().rev().take(5).collect::<Vec<_>>().join("\n").to_lowercase();
    if tail.contains("error") || tail.contains("panicked") || tail.contains("traceback") {
        theme::warn()
    } else {
        theme::text()
    }
}

fn one_line(s: &str, max: usize) -> String {
    let flat = s.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.chars().count() > max {
        format!("{}…", flat.chars().take(max).collect::<String>())
    } else {
        flat
    }
}

/// After every frame: the wall's pages stay only while the wall placed them
/// this frame, and never over a dialog or a menu (`hide`).
pub fn end_frame(hide: bool) {
    #[cfg(target_arch = "wasm32")]
    frames::end_frame(hide);
    #[cfg(not(target_arch = "wasm32"))]
    let _ = hide;
}

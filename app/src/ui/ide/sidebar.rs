//! The sidebar and the phone's tab manager (operator, 2026-11-29: "build in
//! support structure like firefox has ... vertical tabs and mobile management
//! around improved navigation systems").
//!
//! Firefox's sidebar, by behaviour (its code is MPL; Cove takes the idea, as
//! docs/ideas-and-licences.md has it for RStudio): the open tabs as a list
//! down one side - pinned first, the one in front marked, "+ New" under them -
//! a row of tools at its foot, and Customize: vertical tabs or the top strip,
//! collapse to icons (wider again under the pointer, if asked), hide it, put
//! it on the right. On a phone there is no room for a side: a tab count opens
//! every tab full screen, as a phone's browser does.
//!
//! Every action goes through the strip's own `TabAct` (ide.rs tab_act), so
//! the strip, the sidebar and the phone's manager cannot disagree.

use eframe::egui::{self, RichText, Sense};

use super::{tabs::Tabs, DomainInfo, Ide, TabAct};
use crate::ui::kit::icons::Glyph;
use crate::ui::kit::theme;

/// How the person wants to get around, kept with the layout (app.rs Saved).
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(default)]
pub struct NavPrefs {
    /// Tabs down the side instead of along the top.
    pub vertical: bool,
    /// The sidebar as a column of icons.
    pub collapsed: bool,
    /// Collapsed, it widens while the pointer is over it.
    pub expand_on_hover: bool,
    /// On the right instead of the left.
    pub right: bool,
    /// Not shown (the Cove menu and Customize bring it back).
    pub hidden: bool,
    /// Tabs name sites by their domain, not by what they are called
    /// (.cove/site/site.json); off by default (2026-11-30).
    pub domain_names: bool,
}

impl Default for NavPrefs {
    fn default() -> Self {
        NavPrefs { vertical: false, collapsed: false, expand_on_hover: true, right: false, hidden: false, domain_names: false }
    }
}

/// The sidebar's tools, at its foot.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Workspace,
    Sites,
    Builds,
    Atlas,
    Account,
    Messages,
    Sessions,
}

impl Tool {
    /// The views and the tools, in the order the column shows them.
    pub const ALL: [Tool; 7] = [Tool::Workspace, Tool::Sites, Tool::Builds, Tool::Atlas, Tool::Account, Tool::Messages, Tool::Sessions];

    fn glyph(self) -> Glyph {
        match self {
            Tool::Workspace => Glyph::Split,
            Tool::Sites => Glyph::Grid,
            Tool::Builds => Glyph::Build,
            Tool::Atlas => Glyph::Globe,
            Tool::Account => Glyph::Person,
            Tool::Messages => Glyph::Chat,
            Tool::Sessions => Glyph::Clock,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            Tool::Workspace => "Workspace",
            Tool::Sites => "Sites",
            Tool::Builds => "Builds",
            Tool::Atlas => "Atlas",
            Tool::Account => "Account",
            Tool::Messages => "Messages",
            Tool::Sessions => "Other sessions",
        }
    }
}

/// What the app tells the sidebar: the view it is on (marked in the column)
/// and how many messages are new.
#[derive(Clone, Copy, Default)]
pub struct SideIn {
    pub on: Option<Tool>,
    pub unread: usize,
}

/// What a frame of the sidebar did: a tab chosen (the workspace comes
/// forward), a tool asked for.
#[derive(Default)]
pub struct SideOut {
    pub chosen: bool,
    pub tool: Option<Tool>,
}

pub const WIDE: f32 = 236.0;
pub const NARROW: f32 = 52.0;

fn mark_of<'a>(listed: &'a [DomainInfo], host: &str) -> &'a str {
    listed.iter().find(|d| d.host == host).map_or("", |d| d.framework.as_str())
}

impl Ide {
    fn listed(&self) -> Vec<DomainInfo> {
        match &*self.domains.lock().unwrap() {
            Some(Ok(v)) => v.clone(),
            _ => Vec::new(),
        }
    }

    fn active_host(&self) -> Option<String> {
        if self.ndexr_open { None } else { self.domain.as_ref().map(|d| d.host.clone()) }
    }

    /// The sidebar's body, in a side panel app.rs lays out: the tabs, + New,
    /// the tools, Customize. `wide` false draws the column of icons.
    pub fn sidebar(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, prefs: &mut NavPrefs, wide: bool, at: SideIn) -> SideOut {
        let listed = self.listed();
        let active = self.active_host();
        let busy = self.tab_busy.lock().unwrap().clone().unwrap_or_default();
        let coarse = crate::ui::kit::device::coarse();
        let row_h = if coarse { 42.0 } else { 34.0 };
        let mut act: Option<TabAct> = None;
        let mut out = SideOut::default();
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.add_space(6.0);
        // The tabs, scrolling when there are many; the foot stays put.
        // Room for the foot: a row of tools and Customize at full width; a
        // column of them, as Firefox's collapsed sidebar has it, at icon width.
        let tool_h = if coarse { 42.0 } else { 36.0 };
        let foot = if wide { 2.0 * tool_h + 24.0 } else { (Tool::ALL.len() as f32 + 1.0) * tool_h + 30.0 };
        let dragging = self.tab_drag.clone().filter(|h| self.tabs.open.contains(h));
        egui::ScrollArea::vertical().id_salt("sidebar-tabs").max_height((ui.available_height() - foot).max(80.0)).auto_shrink([false, true]).show(ui, |ui| {
            let open = self.tabs.open.clone();
            let n_pinned = open.iter().filter(|h| self.tabs.is_pinned(h)).count();
            let mut rects: Vec<egui::Rect> = Vec::with_capacity(open.len());
            for (i, host) in open.iter().enumerate() {
                if i == n_pinned && n_pinned > 0 {
                    rule(ui);
                }
                let on = active.as_deref() == Some(host.as_str());
                let going = busy.get(host).copied().unwrap_or(0);
                // A row is dragged to move its tab (operator, 2026-11-29: "drag
                // and drop"). On touch a drag on the list scrolls it, so there
                // the grip at the row's end moves the tab, or a long press at
                // icon width.
                let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), if coarse { Sense::click() } else { Sense::click_and_drag() });
                rects.push(rect);
                let grip_rect = egui::Rect::from_center_size(egui::pos2(rect.right() - 44.0, rect.center().y), egui::vec2(22.0, row_h));
                let grip = (coarse && wide).then(|| ui.interact(grip_rect, resp.id.with("grip"), Sense::drag()));
                let held = coarse && !wide && resp.is_pointer_button_down_on() && ui.input(|i| i.pointer.press_start_time().is_some_and(|t| i.time - t > 0.4));
                if resp.drag_started() || grip.as_ref().is_some_and(|g| g.drag_started()) || (held && dragging.is_none()) {
                    self.tab_drag = Some(host.clone());
                }
                let moving = dragging.as_deref() == Some(host.as_str());
                let hovered = resp.hovered();
                let mut p = ui.painter_at(rect);
                // The tab being moved: drawn faint, so the line shows where it goes.
                if moving {
                    p.multiply_opacity(0.45);
                }
                // In front: the pane's colour, a bar down its edge, its name
                // bold - a shape and a weight, not a shade (theme::selected_bar).
                if on {
                    p.rect_filled(rect, 8.0, theme::bg());
                    let bar = if prefs.right { egui::Rect::from_min_max(egui::pos2(rect.right() - 3.0, rect.top() + 6.0), egui::pos2(rect.right(), rect.bottom() - 6.0)) } else { egui::Rect::from_min_max(egui::pos2(rect.left(), rect.top() + 6.0), egui::pos2(rect.left() + 3.0, rect.bottom() - 6.0)) };
                    p.rect_filled(bar, 1.5, theme::text_strong());
                } else if hovered {
                    p.rect_filled(rect, 8.0, theme::surface_hi());
                }
                if going > 0 {
                    theme::working_glow(ui, &p, rect, egui::CornerRadius::same(8));
                }
                let icon = egui::Rect::from_center_size(egui::pos2(if wide { rect.left() + 22.0 } else { rect.center().x }, rect.center().y), egui::vec2(18.0, 18.0));
                // The site's own icon first, its framework as a small badge on
                // it (2026-11-30: "less framework and more whatever the site is
                // for"); the framework's mark alone until a site has one.
                let mark = mark_of(&listed, host);
                let own = listed.iter().any(|d| d.host == *host && d.site_icon) && {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(icon));
                    crate::ui::kit::site_icon::draw(&mut child, &self.backend, host, 18.0)
                };
                if own && !mark.is_empty() {
                    let badge = egui::Rect::from_center_size(icon.right_bottom() + egui::vec2(-1.0, -1.0), egui::vec2(10.0, 10.0));
                    ui.painter().circle_filled(badge.center(), 6.0, theme::surface());
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(badge));
                    crate::ui::kit::frameworks::icon(&mut child, mark, 10.0);
                }
                let drawn = own || (!mark.is_empty() && {
                    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(icon));
                    crate::ui::kit::frameworks::icon(&mut child, mark, 18.0).is_some()
                });
                if !drawn {
                    let first = Tabs::short(host).chars().next().unwrap_or('?').to_ascii_uppercase();
                    p.text(icon.center(), egui::Align2::CENTER_CENTER, first, theme::display(13.0), theme::text_strong());
                }
                if going > 0 {
                    let c = icon.right_top() + egui::vec2(-1.0, 2.0);
                    p.circle_filled(c, 4.5, theme::surface());
                    p.circle_filled(c, 3.5, theme::ok());
                }
                let mut close = false;
                if wide {
                    let show_x = on || hovered || coarse;
                    let x_rect = egui::Rect::from_center_size(egui::pos2(rect.right() - 16.0, rect.center().y), egui::vec2(22.0, 22.0));
                    let right = if show_x { x_rect.left() - 4.0 } else { rect.right() - 8.0 };
                    let right = if grip.is_some() { right.min(grip_rect.left() - 4.0) } else { right };
                    let font = if on { theme::display(13.0) } else { egui::FontId::proportional(13.0) };
                    let mut job = egui::text::LayoutJob::single_section(listed.iter().find(|d| d.host == *host).filter(|d| !prefs.domain_names && !d.site_name.is_empty()).map_or_else(|| Tabs::short(host).to_owned(), |d| d.site_name.clone()), egui::TextFormat { font_id: font, color: if on { theme::text_strong() } else { theme::text() }, ..Default::default() });
                    job.wrap = egui::text::TextWrapping::truncate_at_width((right - icon.right() - 10.0).max(20.0));
                    let g = p.layout_job(job);
                    p.galley(egui::pos2(icon.right() + 10.0, rect.center().y - g.size().y / 2.0), g, theme::text());
                    if show_x && !self.tabs.is_pinned(host) {
                        let xr = ui.interact(x_rect, resp.id.with("x"), Sense::click());
                        let c = if xr.hovered() { theme::text_strong() } else { theme::text() };
                        if xr.hovered() {
                            p.rect_filled(x_rect, 6.0, theme::surface_hi());
                        }
                        crate::ui::kit::icons::paint(&p, x_rect, Glyph::Close, c);
                        close = xr.on_hover_text("close").clicked();
                    }
                }
                if let Some(g) = &grip {
                    let c = if g.hovered() || moving { theme::text_strong() } else { theme::text() };
                    crate::ui::kit::icons::paint(&p, grip_rect.shrink2(egui::vec2(2.0, (row_h - 18.0) / 2.0)), Glyph::Grip, c);
                }
                let info = listed.iter().find(|d| &d.host == host);
                let full = info.map_or(host.clone(), |d| if d.title.is_empty() { d.host.clone() } else { format!("{} · {}", d.host, d.title) });
                let how = if coarse { "hold, or drag the dots at its end, to move" } else { "drag to move" };
                let resp = resp.on_hover_text(format!("{full}\nright-click: the tab menu · middle-click: close · {how}"));
                if close || resp.middle_clicked() {
                    act = Some(TabAct::Close(vec![host.clone()]));
                } else if resp.clicked() {
                    out.chosen = true;
                    if !on {
                        act = Some(TabAct::Switch(host.clone()));
                    }
                }
                resp.context_menu(|ui| {
                    theme::chrome_menu(ui, 240.0);
                    if let Some(a) = self.tab_menu(ui, host, on, true) {
                        act = Some(a);
                    }
                });
            }
            // A tab being dragged: a line where it would land, and there it
            // goes when let go. The line stops where `place` keeps it - a
            // pinned tab above the rule, the rest below it.
            if let Some(dragged) = dragging.clone() {
                let pointer = ui.ctx().pointer_interact_pos();
                let released = ui.input(|i| i.pointer.any_released());
                if let Some(pos) = pointer {
                    let centres: Vec<f32> = rects.iter().map(|r| r.center().y).collect();
                    let at = drop_at(&centres, pos.y, self.tabs.is_pinned(&dragged), n_pinned);
                    let y = rects.get(at).map_or_else(|| rects.last().map_or(pos.y, |r| r.bottom() + 1.0), |r| r.top() - 1.0);
                    let x = rects.first().map_or(ui.max_rect().x_range(), |r| r.x_range()).shrink(4.0);
                    ui.painter().hline(x, y, egui::Stroke::new(2.0, theme::text_strong()));
                    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
                    // Near the list's top or bottom edge, it scrolls, so a long
                    // list can be reordered end to end.
                    let clip = ui.clip_rect();
                    let edge = 28.0;
                    let dy = if pos.y < clip.top() + edge { 8.0 } else if pos.y > clip.bottom() - edge { -8.0 } else { 0.0 };
                    if dy != 0.0 {
                        ui.scroll_with_delta(egui::vec2(0.0, dy));
                        ui.ctx().request_repaint();
                    }
                    if released {
                        self.tabs.place(&dragged, at);
                    }
                }
                if released || pointer.is_none() {
                    self.tab_drag = None;
                }
            }
            // + New, under the tabs as Firefox has it.
            let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), row_h), Sense::click());
            if resp.hovered() {
                ui.painter().rect_filled(rect, 8.0, theme::surface_hi());
            }
            let icon = egui::Rect::from_center_size(egui::pos2(if wide { rect.left() + 22.0 } else { rect.center().x }, rect.center().y), egui::vec2(16.0, 16.0));
            crate::ui::kit::icons::paint(ui.painter(), icon, Glyph::Plus, theme::text_strong());
            if wide {
                ui.painter().text(egui::pos2(icon.right() + 10.0, rect.center().y), egui::Align2::LEFT_CENTER, "New project", egui::FontId::proportional(13.0), theme::text_strong());
            }
            if resp.on_hover_text("a new project, or open one (Projects)").clicked() {
                act = Some(TabAct::New);
                out.chosen = true;
            }
        });
        // The foot, as Firefox's: the views and tools, each one icon in one
        // place - stacked at icon width, a row at full width - and Customize
        // (the cog) apart at the very bottom. The view in use has a bar beside
        // its icon; Messages carries its count.
        ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
            ui.add_space(6.0);
            let gear = tool_button(ui, Glyph::Gear, "Customize the sidebar: vertical tabs, icons only, side, hide", false, 0, tool_h, if wide { Some("Customize") } else { None });
            customize_menu(&gear, prefs);
            ui.add_space(6.0);
            let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 9.0), Sense::hover());
            ui.painter().hline(r.x_range().shrink(10.0), r.center().y, egui::Stroke::new(1.0, theme::moss()));
            let mut clicked = None;
            if wide {
                ui.allocate_ui_with_layout(egui::vec2(ui.available_width(), tool_h), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;
                    let w = ui.available_width() / Tool::ALL.len() as f32;
                    for t in Tool::ALL {
                        let n = if t == Tool::Messages { at.unread } else { 0 };
                        if tool_cell(ui, t, at.on == Some(t), n, egui::vec2(w, tool_h)).clicked() {
                            clicked = Some(t);
                        }
                    }
                });
            } else {
                for t in Tool::ALL.iter().rev() {
                    let n = if *t == Tool::Messages { at.unread } else { 0 };
                    if tool_cell(ui, *t, at.on == Some(*t), n, egui::vec2(ui.available_width(), tool_h)).clicked() {
                        clicked = Some(*t);
                    }
                }
            }
            if clicked.is_some() {
                out.tool = clicked;
            }
        });
        if let Some(a) = act {
            let switching = matches!(a, TabAct::Switch(_) | TabAct::New | TabAct::Reopen);
            out.chosen |= switching;
            self.tab_act(a, active.as_deref(), ctx);
        }
        out
    }

    /// The tab count a phone's browser shows: a rounded square with how many
    /// tabs are open. A tap opens every tab full screen (tab_manager).
    pub fn tab_count_button(&mut self, ui: &mut egui::Ui) -> egui::Response {
        let n = self.tabs.open.len();
        let (rect, resp) = ui.allocate_exact_size(egui::vec2(40.0, 40.0), Sense::click());
        let sq = egui::Rect::from_center_size(rect.center(), egui::vec2(24.0, 24.0));
        ui.painter().rect_stroke(sq, 5.0, egui::Stroke::new(2.0, theme::text_strong()), egui::StrokeKind::Inside);
        ui.painter().text(sq.center(), egui::Align2::CENTER_CENTER, if n > 99 { "∞".to_owned() } else { n.to_string() }, theme::display(12.5), theme::text_strong());
        if resp.clicked() {
            self.tab_manager_open = true;
        }
        resp.on_hover_text("every open tab")
    }

    /// Every tab, full screen, on a phone: a row a thumb finds for each - its
    /// mark, name and what it is, ✕ to close - the one in front marked; New
    /// project, Reopen closed tab and Close the others at the foot. Returns
    /// true when a tab was chosen.
    pub fn tab_manager(&mut self, ctx: &egui::Context) -> bool {
        if !self.tab_manager_open {
            return false;
        }
        let listed = self.listed();
        let active = self.active_host();
        let mut act: Option<TabAct> = None;
        let mut close_it = false;
        let screen = ctx.content_rect();
        egui::Area::new(egui::Id::new("tab-manager")).order(egui::Order::Foreground).fixed_pos(screen.min).show(ctx, |ui| {
            egui::Frame::new().fill(theme::ground()).inner_margin(egui::Margin::symmetric(12, 10)).show(ui, |ui| {
                ui.set_width(screen.width() - 24.0);
                ui.set_height(screen.height() - 20.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(match self.tabs.open.len() { 1 => "1 tab".to_owned(), n => format!("{n} tabs") }).font(theme::display(20.0)).color(theme::text_strong()));
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.add(egui::Button::new(RichText::new("Done").font(theme::display(15.0))).min_size(egui::vec2(72.0, 40.0))).clicked() {
                            close_it = true;
                        }
                    });
                });
                ui.add_space(8.0);
                egui::ScrollArea::vertical().max_height(screen.height() - 170.0).auto_shrink([false, false]).show(ui, |ui| {
                    for host in self.tabs.open.clone() {
                        let on = active.as_deref() == Some(host.as_str());
                        let info = listed.iter().find(|d| d.host == host);
                        let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 60.0), Sense::click());
                        let p = ui.painter_at(rect);
                        p.rect_filled(rect.shrink2(egui::vec2(0.0, 3.0)), 12.0, if on { theme::bg() } else { theme::surface() });
                        if on {
                            p.rect_filled(egui::Rect::from_min_max(egui::pos2(rect.left(), rect.top() + 12.0), egui::pos2(rect.left() + 4.0, rect.bottom() - 12.0)), 2.0, theme::text_strong());
                        }
                        let icon = egui::Rect::from_center_size(egui::pos2(rect.left() + 28.0, rect.center().y), egui::vec2(24.0, 24.0));
                        let mark = mark_of(&listed, &host);
                        let drawn = !mark.is_empty() && {
                            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(icon));
                            crate::ui::kit::frameworks::icon(&mut child, mark, 24.0).is_some()
                        };
                        if !drawn {
                            p.text(icon.center(), egui::Align2::CENTER_CENTER, Tabs::short(&host).chars().next().unwrap_or('?').to_ascii_uppercase(), theme::display(16.0), theme::text_strong());
                        }
                        let x_rect = egui::Rect::from_center_size(egui::pos2(rect.right() - 26.0, rect.center().y), egui::vec2(40.0, 40.0));
                        let room = (x_rect.left() - icon.right() - 20.0).max(40.0);
                        let name_font = if on { theme::display(16.0) } else { egui::FontId::proportional(16.0) };
                        let mut job = egui::text::LayoutJob::single_section(Tabs::short(&host).to_owned(), egui::TextFormat { font_id: name_font, color: theme::text_strong(), ..Default::default() });
                        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
                        let g = p.layout_job(job);
                        p.galley(egui::pos2(icon.right() + 14.0, rect.center().y - 18.0), g, theme::text_strong());
                        let what = info.map_or(String::new(), |d| if d.title.is_empty() { d.host.clone() } else { d.title.clone() });
                        let mut job = egui::text::LayoutJob::single_section(what, egui::TextFormat { font_id: egui::FontId::proportional(13.0), color: theme::text(), ..Default::default() });
                        job.wrap = egui::text::TextWrapping::truncate_at_width(room);
                        let g = p.layout_job(job);
                        p.galley(egui::pos2(icon.right() + 14.0, rect.center().y + 3.0), g, theme::text());
                        let xr = ui.interact(x_rect, resp.id.with("x"), Sense::click());
                        crate::ui::kit::icons::paint(&p, x_rect.shrink(10.0), Glyph::Close, theme::text_strong());
                        if xr.clicked() {
                            act = Some(TabAct::Close(vec![host.clone()]));
                        } else if resp.clicked() {
                            act = Some(TabAct::Switch(host.clone()));
                            close_it = true;
                        }
                    }
                });
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    let big = |t: &str| egui::Button::new(RichText::new(t).size(15.0)).min_size(egui::vec2(0.0, 44.0));
                    if ui.add(theme::primary_button("+ New project").min_size(egui::vec2(0.0, 44.0))).clicked() {
                        act = Some(TabAct::New);
                        close_it = true;
                    }
                    if !self.tabs.closed.is_empty() && ui.add(big("Reopen closed")).clicked() {
                        act = Some(TabAct::Reopen);
                        close_it = true;
                    }
                    if let Some(a) = active.as_deref() {
                        let others = self.tabs.others(a);
                        if !others.is_empty() && ui.add(big(&format!("Close {} others", others.len()))).clicked() {
                            act = Some(TabAct::Close(others));
                        }
                    }
                });
            });
        });
        let chosen = matches!(act, Some(TabAct::Switch(_) | TabAct::New | TabAct::Reopen));
        if let Some(a) = act {
            self.tab_act(a, active.as_deref(), ctx);
        }
        if close_it {
            self.tab_manager_open = false;
        }
        chosen
    }
}

/// One view or tool in the foot: its icon centred in `size`, a bar beside it
/// when it is the view in use, its count in a badge, its name on hover.
fn tool_cell(ui: &mut egui::Ui, t: Tool, on: bool, count: usize, size: egui::Vec2) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let p = ui.painter_at(rect);
    let sq = egui::Rect::from_center_size(rect.center(), egui::vec2(size.y - 4.0, size.y - 4.0).min(egui::vec2(size.x - 4.0, size.y - 4.0)));
    if on {
        p.rect_filled(sq, 8.0, theme::bg());
        p.rect_filled(egui::Rect::from_min_max(egui::pos2(sq.left() + 6.0, sq.bottom() - 3.0), egui::pos2(sq.right() - 6.0, sq.bottom())), 1.5, theme::text_strong());
    } else if resp.hovered() {
        p.rect_filled(sq, 8.0, theme::surface_hi());
    }
    let c = if on || resp.hovered() { theme::text_strong() } else { theme::text() };
    crate::ui::kit::icons::paint(&p, egui::Rect::from_center_size(rect.center(), egui::vec2(18.0, 18.0)), t.glyph(), c);
    if count > 0 {
        let at = rect.center() + egui::vec2(8.0, -8.0);
        p.circle_filled(at, 7.5, theme::amber());
        p.text(at, egui::Align2::CENTER_CENTER, if count > 9 { "9+".to_owned() } else { count.to_string() }, theme::display(9.5), theme::bg());
    }
    resp.on_hover_text(if count > 0 { format!("{} · {count} new", t.word()) } else { t.word().to_owned() })
}

/// The cog at the foot: an icon, and its word beside it at full width.
fn tool_button(ui: &mut egui::Ui, g: Glyph, tip: &str, on: bool, _count: usize, h: f32, word: Option<&str>) -> egui::Response {
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, h), Sense::click());
    let p = ui.painter_at(rect);
    if resp.hovered() || on {
        p.rect_filled(rect.shrink2(egui::vec2(4.0, 2.0)), 8.0, theme::surface_hi());
    }
    let icon_x = if word.is_some() { rect.left() + 22.0 } else { rect.center().x };
    let c = if resp.hovered() { theme::text_strong() } else { theme::text() };
    crate::ui::kit::icons::paint(&p, egui::Rect::from_center_size(egui::pos2(icon_x, rect.center().y), egui::vec2(18.0, 18.0)), g, c);
    if let Some(wd) = word {
        p.text(egui::pos2(icon_x + 18.0, rect.center().y), egui::Align2::LEFT_CENTER, wd, egui::FontId::proportional(13.0), c);
    }
    resp.on_hover_text(tip)
}

/// Where a tab dragged to `y` lands: the index of the row it goes before
/// (`centres.len()` = the end), kept in its group as `Tabs::place` keeps it -
/// a pinned tab among the first `n_pinned`, any other after them.
pub fn drop_at(centres: &[f32], y: f32, pinned: bool, n_pinned: usize) -> usize {
    let at = centres.iter().position(|c| y < *c).unwrap_or(centres.len());
    if pinned { at.min(n_pinned) } else { at.clamp(n_pinned.min(centres.len()), centres.len()) }
}

fn rule(ui: &mut egui::Ui) {
    let (r, _) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 9.0), Sense::hover());
    ui.painter().hline(r.x_range().shrink(8.0), r.center().y, egui::Stroke::new(1.0, theme::moss()));
}

/// Customize, as Firefox's: the choices, each a checkbox, kept at once.
fn customize_menu(r: &egui::Response, prefs: &mut NavPrefs) {
    egui::Popup::menu(r).show(|ui| {
        theme::chrome_menu(ui, 240.0);
        ui.label(RichText::new("Customize sidebar").font(theme::display(14.0)).color(theme::text_strong()));
        ui.add_space(4.0);
        ui.checkbox(&mut prefs.vertical, RichText::new("Vertical tabs").size(13.5));
        ui.add_enabled_ui(prefs.vertical, |ui| {
            ui.checkbox(&mut prefs.collapsed, RichText::new("Icons only").size(13.5));
            ui.add_enabled_ui(prefs.collapsed, |ui| {
                ui.checkbox(&mut prefs.expand_on_hover, RichText::new("Widen under the pointer").size(13.5));
            });
            ui.checkbox(&mut prefs.right, RichText::new("Sidebar on the right").size(13.5));
            ui.checkbox(&mut prefs.hidden, RichText::new("Hide the sidebar").size(13.5));
        });
        ui.add_space(2.0);
        ui.label(RichText::new("The Cove menu brings a hidden sidebar back.").size(12.5).color(theme::text()));
    });
}

#[cfg(test)]
mod tests {
    use super::drop_at;

    #[test]
    fn a_dragged_tab_lands_between_rows_and_stays_in_its_group() {
        // Rows 34 px apart, the first two pinned.
        let c = [17.0, 51.0, 85.0, 119.0, 153.0];
        assert_eq!(drop_at(&c, 0.0, false, 2), 2, "an unpinned tab never goes above the pinned rule");
        assert_eq!(drop_at(&c, 90.0, false, 2), 3);
        assert_eq!(drop_at(&c, 500.0, false, 2), 5, "past the last row: the end");
        assert_eq!(drop_at(&c, 0.0, true, 2), 0);
        assert_eq!(drop_at(&c, 140.0, true, 2), 2, "a pinned tab never goes below the rule");
        assert_eq!(drop_at(&[], 10.0, false, 0), 0);
    }
}

//! Cove in a headset's 3D space (Meta Quest; operator, 2026-12-23: "what does
//! it mean to have a full visual 3D space to work on a project or multiple
//! projects at one time").
//!
//! The headset draws; Cove stays one egui app. web/space/space.js makes the
//! canvas one large sheet and hangs each window of it as a panel of its own
//! round the person, so this side only
//!   - lays the workspace out for that sheet (`layout`), the flat one kept
//!     and put back on the way out,
//!   - tells the page where each window is (`Scene`), as fractions of the sheet,
//!   - does what a controller asks (`Ask`): talk, send, open a project or a mode.
//! The other half of the bridge is `window.coveSpace` in web/index.html.
//! Nothing here runs outside a headset: `on()` is false everywhere else.

use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};

use eframe::egui;
use serde::Serialize;

use crate::api::{Query, TreeView};
use crate::backend::Backend;
use crate::ui::ide::dock::{Grid, Win};
use crate::ui::ide::Tab;

/// Pixels a point has on the sheet: text read at arm's length and a half.
const SHEET_PPP: f32 = 1.5;

/// A window of the sheet, in fractions of its width and height.
#[derive(Serialize, PartialEq, Clone, Debug)]
pub struct Piece {
    /// What it is, the same from frame to frame: where the person put it is
    /// kept under this name.
    pub id: String,
    pub title: String,
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Serialize, PartialEq, Clone, Debug)]
pub struct Model {
    pub path: String,
    pub name: String,
    pub bytes: u64,
    pub modified: i64,
}

/// What the headset draws from.
#[derive(Serialize, PartialEq, Clone, Debug, Default)]
pub struct Scene {
    pub panes: Vec<Piece>,
    /// Menus, dialogs and notices: over the panes, in front of them.
    pub pops: Vec<Piece>,
    pub project: String,
    pub projects: Vec<String>,
    pub mode: String,
    pub models: Vec<Model>,
}

#[derive(Debug, PartialEq, Clone)]
pub enum Ask {
    Project(String),
    Mode(String),
    /// Start (true) or stop listening for the agent's box.
    Talk(bool),
    Send,
}

/// A controller's words, one line each: `talk:1`, `project:<host>`.
pub fn ask(s: &str) -> Option<Ask> {
    let (verb, arg) = s.split_once(':').unwrap_or((s, ""));
    Some(match verb {
        "project" if !arg.is_empty() => Ask::Project(arg.to_owned()),
        "mode" => Ask::Mode(arg.to_owned()),
        "talk" => Ask::Talk(arg == "1"),
        "send" => Ask::Send,
        _ => return None,
    })
}

/// The workspace in space: room for the agent, the code, the app and the
/// console all at once, where a flat screen shows one in front of another.
pub fn layout() -> Grid {
    let win = |tabs: &[Tab], front: Tab| Win { tabs: tabs.to_vec(), front: Some(front) };
    let mut g = Grid {
        cols: vec![
            vec![win(&[Tab::Files, Tab::Tree], Tab::Files)],
            vec![win(&[Tab::Agents], Tab::Agents)],
            vec![win(&[Tab::Editor], Tab::Editor), win(&[Tab::Console, Tab::Environment], Tab::Console)],
            vec![win(&[Tab::App, Tab::Plots, Tab::Viewer, Tab::Account], Tab::App), win(&[Tab::Logs, Tab::Jobs], Tab::Logs)],
        ],
        widths: vec![0.17, 0.25, 0.30, 0.28],
        heights: vec![vec![1.0], vec![1.0], vec![0.68, 0.32], vec![0.72, 0.28]],
        bar: vec![Tab::Messages],
        folded: Vec::new(),
    };
    g.mend();
    g
}

/// `r` as a piece of the sheet `of`; None when nothing of it shows.
pub fn piece(id: String, title: String, r: egui::Rect, of: egui::Rect) -> Option<Piece> {
    let c = r.intersect(of);
    if !c.is_positive() || c.width() < 4.0 || c.height() < 4.0 {
        return None;
    }
    // Four places are a fifth of a pixel, and stop a scene from being new
    // every frame.
    let f = |v: f32| (v * 10_000.0).round() / 10_000.0;
    Some(Piece {
        id,
        title,
        x: f((c.left() - of.left()) / of.width()),
        y: f((c.top() - of.top()) / of.height()),
        w: f(c.width() / of.width()),
        h: f(c.height() / of.height()),
    })
}

/// The bars round the workspace: what lies between the sheet's edge and `body`.
pub fn bars(sheet: egui::Rect, body: egui::Rect) -> Vec<Piece> {
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| egui::Rect::from_min_max(egui::pos2(x0, y0), egui::pos2(x1, y1));
    [
        ("bar-top", r(sheet.left(), sheet.top(), sheet.right(), body.top())),
        ("bar-bottom", r(sheet.left(), body.bottom(), sheet.right(), sheet.bottom())),
        ("bar-left", r(sheet.left(), body.top(), body.left(), body.bottom())),
        ("bar-right", r(body.right(), body.top(), sheet.right(), body.bottom())),
    ]
    .into_iter()
    .filter_map(|(n, r)| piece(n.to_owned(), String::new(), r, sheet))
    .collect()
}

/// A 3D file a headset can hold (space.js loads these).
fn is_model(path: &str) -> bool {
    let p = path.to_ascii_lowercase();
    [".glb", ".gltf", ".stl", ".obj"].iter().any(|e| p.ends_with(e))
}

/// The project's 3D files, newest first: what was just made is on top.
pub fn models(t: &TreeView) -> Vec<Model> {
    let mut out: Vec<Model> = t
        .entries
        .iter()
        .filter(|e| !e.dir && is_model(&e.path) && !e.path.split('/').any(|s| matches!(s, "node_modules" | "target" | ".git")))
        .map(|e| {
            let path = if e.path.starts_with('/') { e.path.clone() } else { format!("{}/{}", t.root.trim_end_matches('/'), e.path) };
            Model { name: path.rsplit('/').next().unwrap_or(&path).to_owned(), path, bytes: e.bytes, modified: e.modified }
        })
        .collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified).then_with(|| a.path.cmp(&b.path)));
    out.truncate(24);
    out
}

/// The flat workspace, kept while the headset has its own.
struct Flat {
    grid: Grid,
    zoom_tab: Option<Tab>,
    zoom: f32,
}

#[derive(Default)]
pub struct Space {
    flat: Option<Flat>,
    /// The headset's own layout, as the person left it this session.
    grid: Option<Grid>,
    sent: Option<Scene>,
    files: Arc<Mutex<Option<(String, Vec<Model>)>>>,
    files_for: String,
    files_at: f64,
    /// The windows drawn this frame.
    pub panes: Vec<(Tab, egui::Rect)>,
}

/// Cove is in a headset's space now.
pub fn on() -> bool {
    js::flag("on")
}

/// This page is a second project's, hung in space by the Cove that made it:
/// it keeps nothing in the browser's store, which is that Cove's.
pub fn child() -> bool {
    js::flag("child")
}

/// A headset that can show Cove in space, and its code has loaded.
pub fn offered() -> bool {
    js::flag("can") && !on()
}

/// Into space. Only from a press: the headset refuses it otherwise.
pub fn enter() {
    js::call("enter", None);
}

/// A controller's A and B, held for the agent's box, which takes them when it
/// is next drawn: 0 nothing, 1 talk, 2 stop.
static TALK: AtomicU8 = AtomicU8::new(0);
static SEND: AtomicBool = AtomicBool::new(false);

pub fn set_talk(on: bool) {
    TALK.store(if on { 1 } else { 2 }, Ordering::Relaxed);
}
pub fn take_talk() -> Option<bool> {
    match TALK.swap(0, Ordering::Relaxed) {
        1 => Some(true),
        2 => Some(false),
        _ => None,
    }
}
pub fn set_send() {
    SEND.store(true, Ordering::Relaxed);
}
pub fn take_send() -> bool {
    SEND.swap(false, Ordering::Relaxed)
}

/// The open app's page as a picture, taken again on every save.
#[derive(Default)]
pub struct Picture {
    of: Option<(String, u64)>,
    busy: bool,
    got: Arc<Mutex<Option<(String, Result<egui::ColorImage, String>)>>>,
    shown: Option<(String, egui::TextureHandle)>,
    error: Option<String>,
}

impl Picture {
    pub fn show(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, backend: &Backend, host: &str, seq: u64) {
        if let Some((h, r)) = self.got.lock().unwrap().take() {
            self.busy = false;
            match r {
                Ok(img) => {
                    self.shown = Some((h, ctx.load_texture("space-page", img, egui::TextureOptions::LINEAR)));
                    self.error = None;
                }
                Err(e) => self.error = Some(e),
            }
        }
        let mut again = false;
        let bar = ui.horizontal(|ui| {
            ui.add_space(8.0);
            again = ui.add_enabled(!self.busy, egui::Button::new("Take a new picture").min_size(egui::vec2(0.0, 34.0))).clicked();
            let words = if self.busy { "Opening the page…" } else { "A picture of the running app, new after each save." };
            ui.label(egui::RichText::new(words).size(14.0).color(crate::ui::kit::theme::text_strong()));
        });
        let _ = bar;
        let want = (host.to_owned(), seq);
        if !self.busy && (again || self.of.as_ref() != Some(&want)) {
            self.of = Some(want);
            self.busy = true;
            let (got, h) = (self.got.clone(), host.to_owned());
            backend.query(Query::PagePicture { host: host.to_owned() }, ctx, move |r: Result<String, String>| {
                *got.lock().unwrap() = Some((h, r.and_then(|b| png(&b))));
            });
        }
        if let Some(e) = &self.error {
            ui.add_space(12.0);
            ui.label(egui::RichText::new(format!("No picture: {e}")).size(15.0).color(crate::ui::kit::theme::text_strong()));
        }
        if let Some((_, t)) = self.shown.as_ref().filter(|(h, _)| h == host) {
            let (room, size) = (ui.available_size(), t.size_vec2());
            let k = (room.x / size.x).min(room.y / size.y).max(0.05);
            ui.vertical_centered(|ui| ui.image(egui::load::SizedTexture::new(t.id(), size * k)));
        }
    }
}

fn png(b64: &str) -> Result<egui::ColorImage, String> {
    let bytes = crate::api::b64_decode(b64).ok_or("the picture did not arrive whole")?;
    let i = image::load_from_memory_with_format(&bytes, image::ImageFormat::Png).map_err(|e| e.to_string())?.to_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw()))
}

impl Space {
    /// Trade the layout in use for the flat one put aside, while in space:
    /// called on both sides of a save, so what is kept is the flat one.
    pub fn swap_flat(&mut self, grid: &mut Grid, zoom_tab: &mut Option<Tab>) {
        if let Some(f) = self.flat.as_mut() {
            std::mem::swap(&mut f.grid, grid);
            std::mem::swap(&mut f.zoom_tab, zoom_tab);
        }
    }

    /// At the start of a frame: into the headset's layout, or back out of it.
    pub fn turn(&mut self, ctx: &egui::Context, grid: &mut Grid, zoom_tab: &mut Option<Tab>) {
        self.panes.clear();
        match (on(), self.flat.is_some()) {
            (true, false) => {
                let next = self.grid.take().unwrap_or_else(layout);
                self.flat = Some(Flat { grid: std::mem::replace(grid, next), zoom_tab: zoom_tab.take(), zoom: ctx.zoom_factor() });
                self.sent = None;
            }
            (false, true) => {
                let f = self.flat.take().expect("checked");
                self.grid = Some(std::mem::replace(grid, f.grid));
                *zoom_tab = f.zoom_tab;
                ctx.set_zoom_factor(f.zoom);
            }
            _ => {}
        }
        if self.flat.is_some() {
            let native = ctx.native_pixels_per_point().unwrap_or(1.0).max(0.1);
            let want = SHEET_PPP / native;
            if (ctx.zoom_factor() - want).abs() > 0.01 {
                ctx.set_zoom_factor(want);
            }
        }
    }

    pub fn asks(&self) -> Vec<Ask> {
        std::iter::from_fn(|| js::call("take", None)).filter_map(|s| ask(&s)).collect()
    }

    /// The project's 3D files, asked for again every 4 s: a model the agent
    /// writes is in the person's hands without asking.
    fn look_for_models(&mut self, ctx: &egui::Context, backend: &Backend, host: &str, path: &str) -> Vec<Model> {
        let now = ctx.input(|i| i.time);
        if path.is_empty() {
            return Vec::new();
        }
        if self.files_for != host || now - self.files_at > 4.0 {
            self.files_for = host.to_owned();
            self.files_at = now;
            let (slot, host) = (self.files.clone(), host.to_owned());
            backend.query(Query::Tree { path: path.to_owned(), all: false }, ctx, move |r: Result<TreeView, String>| {
                if let Ok(t) = r {
                    *slot.lock().unwrap() = Some((host, models(&t)));
                }
            });
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(4));
        self.files.lock().unwrap().as_ref().filter(|(h, _)| h == host).map(|(_, m)| m.clone()).unwrap_or_default()
    }

    /// After a frame: tell the headset what is where, when that changed.
    pub fn tell(&mut self, ctx: &egui::Context, backend: &Backend, body: egui::Rect, path: &str, mut scene: Scene) {
        if self.flat.is_none() {
            return;
        }
        let sheet = ctx.content_rect();
        let project = scene.project.clone();
        scene.models = self.look_for_models(ctx, backend, &project, path);
        scene.panes = bars(sheet, body);
        if self.panes.is_empty() {
            // Another mode (Atlas, Builds, Sites, Account) is one window.
            scene.panes.extend(piece(format!("mode-{}", scene.mode), scene.mode.clone(), body, sheet));
        } else {
            scene.panes.extend(self.panes.iter().filter_map(|(t, r)| piece(format!("{t:?}"), t.name().to_owned(), *r, sheet)));
        }
        scene.pops = ctx.memory(|m| {
            m.areas()
                .visible_layer_ids()
                .into_iter()
                .filter(|l| !matches!(l.order, egui::Order::Background))
                .filter_map(|l| m.area_rect(l.id).map(|r| (l, r)))
                // A dialog's shade covers the sheet; the dialog is its own.
                .filter(|(_, r)| r.width() < sheet.width() * 0.9 || r.height() < sheet.height() * 0.9)
                .filter_map(|(l, r)| piece(format!("pop-{:x}", l.id.value()), String::new(), r.expand(6.0), sheet))
                .collect()
        });
        if self.sent.as_ref() != Some(&scene) {
            js::call("scene", serde_json::to_string(&scene).ok().as_deref());
            self.sent = Some(scene);
        }
    }
}

#[cfg(target_arch = "wasm32")]
mod js {
    use wasm_bindgen::{JsCast, JsValue};

    fn bridge() -> Option<JsValue> {
        js_sys::Reflect::get(&web_sys::window()?.into(), &"coveSpace".into()).ok().filter(|v| v.is_object())
    }

    pub fn flag(name: &str) -> bool {
        bridge().and_then(|b| js_sys::Reflect::get(&b, &name.into()).ok()).is_some_and(|v| v.is_truthy())
    }

    pub fn call(name: &str, arg: Option<&str>) -> Option<String> {
        let b = bridge()?;
        let f: js_sys::Function = js_sys::Reflect::get(&b, &name.into()).ok()?.dyn_into().ok()?;
        f.call1(&b, &arg.map_or(JsValue::UNDEFINED, JsValue::from_str)).ok()?.as_string()
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod js {
    pub fn flag(_: &str) -> bool {
        false
    }
    pub fn call(_: &str, _: Option<&str>) -> Option<String> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::TreeEntry;

    #[test]
    fn space_shows_the_agent_the_code_the_app_and_the_console_at_once() {
        let g = layout();
        let shown: Vec<Tab> = g.windows().iter().filter_map(|at| g.win(*at).and_then(|w| w.shown())).collect();
        for t in [Tab::Agents, Tab::Editor, Tab::App, Tab::Console, Tab::Files, Tab::Logs] {
            assert!(shown.contains(&t), "{t:?} is in front of a window of its own");
        }
        let sum: f32 = g.widths.iter().sum();
        assert!((sum - 1.0).abs() < 0.001, "{sum}");
    }

    #[test]
    fn the_flat_layout_comes_back_untouched_when_there_is_no_headset() {
        let ctx = egui::Context::default();
        let (mut g, mut z) = (Grid::default(), Some(Tab::App));
        let mut s = Space::default();
        s.turn(&ctx, &mut g, &mut z);
        assert!(g == Grid::default() && z == Some(Tab::App) && s.asks().is_empty());
        assert!(!on() && !offered() && !child());
        s.swap_flat(&mut g, &mut z);
        assert!(g == Grid::default() && z == Some(Tab::App), "a save outside a headset is what it was");
    }

    #[test]
    fn a_controller_is_understood_and_noise_is_not() {
        assert_eq!(ask("talk:1"), Some(Ask::Talk(true)));
        assert_eq!(ask("talk:0"), Some(Ask::Talk(false)));
        assert_eq!(ask("send"), Some(Ask::Send));
        assert_eq!(ask("project:a.ndexr.io"), Some(Ask::Project("a.ndexr.io".into())));
        assert_eq!(ask("project:"), None);
        assert_eq!(ask("rm:-rf"), None);
    }

    #[test]
    fn a_held_a_is_heard_once_and_b_sends_once() {
        set_talk(true);
        assert_eq!((take_talk(), take_talk()), (Some(true), None));
        set_talk(false);
        assert_eq!(take_talk(), Some(false));
        set_send();
        assert!(take_send() && !take_send());
    }

    #[test]
    fn pieces_are_fractions_of_the_sheet_and_bars_are_what_is_left() {
        let sheet = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(2000.0, 1000.0));
        let p = piece("a".into(), String::new(), egui::Rect::from_min_size(egui::pos2(500.0, 100.0), egui::vec2(1000.0, 2000.0)), sheet).unwrap();
        assert_eq!((p.x, p.y, p.w, p.h), (0.25, 0.1, 0.5, 0.9), "cut to the sheet");
        assert!(piece("off".into(), String::new(), egui::Rect::from_min_size(egui::pos2(3000.0, 0.0), egui::vec2(9.0, 9.0)), sheet).is_none());
        let b = bars(sheet, egui::Rect::from_min_max(egui::pos2(0.0, 40.0), egui::pos2(2000.0, 960.0)));
        assert_eq!(b.iter().map(|b| b.id.as_str()).collect::<Vec<_>>(), ["bar-top", "bar-bottom"]);
    }

    #[test]
    fn models_are_the_projects_own_newest_first() {
        let e = |p: &str, m: i64| TreeEntry { path: p.into(), dir: false, bytes: 1, files: 0, depth: 0, modified: m, link: false, unread: false, partial: false };
        let t = TreeView { root: "/p".into(), entries: vec![e("old.stl", 1), e("new/ship.GLB", 9), e("a.txt", 99), e("node_modules/x.glb", 50)], bytes: 0, files: 0, cut: false };
        let m = models(&t);
        assert_eq!(m.iter().map(|m| m.path.as_str()).collect::<Vec<_>>(), ["/p/new/ship.GLB", "/p/old.stl"]);
        assert_eq!(m[0].name, "ship.GLB");
    }
}

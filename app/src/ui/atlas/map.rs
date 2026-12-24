//! The Atlas's Map: every piece of the stack as a tile, in its layer, sized by
//! how much of the stack rests on it (operator, 2026-12-23: "rethink Atlas and
//! find more improved ways of visualizing these systems").
//!
//! In Space a star's place says little and names lie over each other. Here
//! the layers stand on one another as the stack does - the kernel at the
//! foot, applications at the top - so up and down mean "rests on"; a large
//! tile is one much depends on; and the shade answers the question picked
//! (`Lens`). A shade is always a class with a name and a count in the key, a
//! step of lightness apart from its neighbours, never a hue alone.
//!
//! A click lights what the tile stands on (brightest) and what stands on it
//! (its own colour), and dims the rest. A layer's name opens the layer over
//! the whole map, its tiles by toolchain, category or steward.

use super::*;
use crate::catalog::graph::{Graph, FAR};
use crate::ui::kit::{bar, treemap};

/// What the tiles' shade says.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub(super) enum Lens {
    #[default]
    Rests,
    Origin,
    Time,
    Machines,
}

impl Lens {
    const ALL: [(Lens, &'static str, &'static str); 4] = [
        (Lens::Rests, "What rests on it", "how many others stand on each, directly or through others"),
        (Lens::Origin, "Where it came from", "compiled here, compiled here with patches, a binary built elsewhere, or nothing to compile"),
        (Lens::Time, "Time to build", "the usual time of its recorded builds"),
        (Lens::Machines, "Kinds of computer", "x86-64, arm64 and NVIDIA's CUDA: how many of the three it is built for"),
    ];

    fn classes(self) -> &'static [&'static str] {
        match self {
            Lens::Rests => &["nothing", "1 to 9", "10 to 99", "100 to 999", "1,000 or more"],
            Lens::Origin => &["not recorded", "nothing to compile", "compiled here", "compiled here, patched", "binary built elsewhere"],
            Lens::Time => &["not timed", "under a minute", "1 to 10 minutes", "10 minutes to an hour", "over an hour"],
            Lens::Machines => &["not recorded", "one", "two", "all three"],
        }
    }
}

fn class_of_count(n: u32) -> u8 {
    match n {
        0 => 0,
        1..=9 => 1,
        10..=99 => 2,
        100..=999 => 3,
        _ => 4,
    }
}

fn class_of_secs(s: Option<i64>) -> u8 {
    match s {
        None => 0,
        Some(s) if s < 60 => 1,
        Some(s) if s < 600 => 2,
        Some(s) if s < 3600 => 3,
        Some(_) => 4,
    }
}

/// The scene's edges as a graph, what rests on each node, and each node's
/// class under every lens: once per scene.
pub(super) struct Weighed {
    key: (u64, usize),
    pub graph: Graph,
    pub resting: Vec<u32>,
}

/// One block of the map: a layer, or in an opened layer one of its groups.
struct Block {
    layer: Layer,
    name: String,
    n: usize,
    rect: Rect,
    head: Rect,
}

struct Laid {
    at: (Rect, Option<Layer>, (u64, usize)),
    blocks: Vec<Block>,
    tiles: Vec<(u32, Rect)>,
}

#[derive(Default)]
pub(super) struct Map {
    pub lens: Lens,
    /// The one class of the key the person picked out.
    only: Option<u8>,
    /// The layer opened over the whole map.
    pub open: Option<Layer>,
    /// How far down a map taller than its window is, and the drag on it.
    scroll: f32,
    drag: f32,
    laid: Option<Laid>,
    /// What the picked tile stands on and what stands on it, in steps.
    reach: Option<(u32, (u64, usize), Vec<u16>, Vec<u16>)>,
    classes: Option<((u64, usize, Lens, bool, bool), Vec<u8>)>,
    mesh: Option<(MeshKey, Arc<egui::Mesh>)>,
}

type MeshKey = (Rect, Option<Layer>, (u64, usize), Lens, Option<u8>, Option<u32>, String, usize, bool);

/// The map's rows, top down: who stands on whom.
const ROWS: [(&[Layer], f32, f32); 6] = [
    (&[Layer::Domain], 0.10, 44.0),
    (&[Layer::Combo, Layer::Env], 0.09, 44.0),
    (&[Layer::R, Layer::Python, Layer::Rust, Layer::Julia], 0.43, 120.0),
    (&[Layer::EasyBuild], 0.24, 80.0),
    (&[Layer::Prefix], 0.10, 44.0),
    (&[Layer::Kernel], 0.04, 36.0),
];

const HEAD: f32 = 19.0;
const GAP: f32 = 5.0;

/// A tile's weight for its size: large for what much rests on, still a tile
/// for what nothing does.
fn weight(resting: u32) -> f32 {
    (resting as f32 + 1.0).powf(0.72)
}

fn mix(a: Color32, b: Color32, f: f32) -> Color32 {
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * f.clamp(0.0, 1.0)).round() as u8;
    Color32::from_rgb(m(a.r(), b.r()), m(a.g(), b.g()), m(a.b(), b.b()))
}

/// A class's fill: its layer's colour, in even steps of lightness from the
/// ground; the last step of the longer keys goes on past it to the text's own
/// colour, so the class that matters most is the one that stands out most.
fn shade(layer: Color32, class: u8, of: usize) -> Color32 {
    let f = class as f32 / (of.max(2) - 1) as f32;
    if f >= 1.0 {
        mix(layer, theme::text_strong(), 0.55)
    } else {
        mix(theme::surface_hi(), layer, 0.12 + 0.95 * f)
    }
}

/// Black or white, whichever reads on `c`.
fn ink_on(c: Color32) -> Color32 {
    let l = 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
    if l > 130.0 { Color32::from_rgb(0x10, 0x14, 0x1a) } else { Color32::from_rgb(0xf4, 0xf6, 0xf8) }
}

fn in_map(l: Layer) -> bool {
    ROWS.iter().any(|r| r.0.contains(&l))
}

/// The tiles of `nodes` within `rect`, most rested-on first.
fn tile(nodes: &mut [u32], resting: &[u32], rect: Rect, out: &mut Vec<(u32, Rect)>) {
    nodes.sort_by_key(|&k| (std::cmp::Reverse(resting[k as usize]), k));
    let ws: Vec<f32> = nodes.iter().map(|&k| weight(resting[k as usize])).collect();
    out.extend(nodes.iter().copied().zip(treemap::layout(&ws, rect)));
}

fn lay(sc: &Scene, resting: &[u32], rect: Rect, open: Option<Layer>, key: (u64, usize)) -> Laid {
    let (mut blocks, mut tiles) = (Vec::new(), Vec::new());
    let of = |l: Layer| -> Vec<u32> { (0..sc.nodes.len() as u32).filter(|&k| sc.nodes[k as usize].layer == l).collect() };
    if let Some(layer) = open {
        let mut groups: HashMap<&str, Vec<u32>> = HashMap::new();
        for k in of(layer) {
            groups.entry(sc.nodes[k as usize].group.as_str()).or_default().push(k);
        }
        let mut groups: Vec<(&str, Vec<u32>, f32)> = groups
            .into_iter()
            .map(|(g, v)| {
                let w = v.iter().map(|&k| weight(resting[k as usize])).sum();
                (g, v, w)
            })
            .collect();
        groups.sort_by(|a, b| b.2.total_cmp(&a.2).then(a.0.cmp(b.0)));
        let ws: Vec<f32> = groups.iter().map(|g| g.2).collect();
        for ((name, mut v, _), r) in groups.into_iter().zip(treemap::layout(&ws, rect)) {
            let r = r.shrink(1.5);
            let roomy = r.width() > 56.0 && r.height() > 44.0;
            let head = if roomy { r.with_max_y(r.top() + HEAD) } else { Rect::from_min_size(r.min, Vec2::ZERO) };
            blocks.push(Block { layer, name: if name.is_empty() { layer.label().to_owned() } else { name.to_owned() }, n: v.len(), rect: r, head });
            tile(&mut v, resting, if roomy { r.with_min_y(head.bottom()) } else { r }, &mut tiles);
        }
    } else {
        let rows: Vec<(Vec<(Layer, Vec<u32>)>, f32, f32)> = ROWS
            .iter()
            .map(|(ls, share, least)| (ls.iter().map(|&l| (l, of(l))).filter(|x| !x.1.is_empty()).collect::<Vec<_>>(), *share, *least))
            .filter(|r| !r.0.is_empty())
            .collect();
        let shares: f32 = rows.iter().map(|r| r.1).sum();
        let free = rect.height() - GAP * (rows.len().saturating_sub(1)) as f32;
        let hs: Vec<f32> = rows.iter().map(|r| (free * r.1 / shares).max(r.2)).collect();
        // The least heights are taken from the tallest row, which can give.
        let over = hs.iter().sum::<f32>() - free;
        let tallest = (0..hs.len()).max_by(|&a, &b| hs[a].total_cmp(&hs[b])).unwrap_or(0);
        let mut y = rect.top();
        for (i, (cols, _, _)) in rows.into_iter().enumerate() {
            let h = if i == tallest { (hs[i] - over).max(60.0) } else { hs[i] };
            let row = Rect::from_min_max(Pos2::new(rect.left(), y), Pos2::new(rect.right(), y + h));
            y += h + GAP;
            // Side by side, wider for more, but 14,507 R packages leave Rust's
            // thousand room to be read.
            let ws: Vec<f32> = cols.iter().map(|c| (c.1.len() as f32).powf(0.4)).collect();
            let sum: f32 = ws.iter().sum();
            let free = row.width() - GAP * (cols.len() - 1) as f32;
            let mut x = row.left();
            for ((layer, mut v), w) in cols.into_iter().zip(ws) {
                let w = free * w / sum;
                let r = Rect::from_min_max(Pos2::new(x, row.top()), Pos2::new(x + w, row.bottom()));
                x += w + GAP;
                let head = r.with_max_y(r.top() + HEAD);
                blocks.push(Block { layer, name: layer.label().to_owned(), n: v.len(), rect: r, head });
                tile(&mut v, resting, r.with_min_y(head.bottom()), &mut tiles);
            }
        }
    }
    Laid { at: (rect, open, key), blocks, tiles }
}

impl Atlas {
    /// The graph and its counts for the scene on screen.
    pub(super) fn weigh(&mut self) -> Option<Arc<Weighed>> {
        let sc = self.scene.as_ref()?;
        let key = (sc.key, sc.nodes.len());
        if self.weighed.as_ref().is_none_or(|w| w.key != key) {
            let mut up = vec![Vec::new(); sc.nodes.len()];
            for e in &sc.edges {
                up[e.from as usize].push(e.to);
            }
            let graph = Graph::new(up);
            let resting = graph.resting();
            self.weighed = Some(Arc::new(Weighed { key, graph, resting }));
        }
        self.weighed.clone()
    }

    /// Each node's class under the lens on, kept until something it reads
    /// changes.
    fn classes(&mut self, cat: Option<&Catalog>, w: &Weighed) -> Vec<u8> {
        let (prov, patches) = (self.prov.slot.lock().unwrap(), self.patches.slot.lock().unwrap());
        let key = (w.key.0, w.key.1, self.map.lens, prov.is_some(), patches.is_some());
        if let Some((k, v)) = &self.map.classes {
            if *k == key {
                return v.clone();
            }
        }
        let Some(sc) = &self.scene else { return Vec::new() };
        let v: Vec<u8> = sc
            .nodes
            .iter()
            .enumerate()
            .map(|(k, n)| match self.map.lens {
                Lens::Rests => class_of_count(w.resting[k]),
                Lens::Time => class_of_secs(n.sw.zip(cat).and_then(|(i, c)| c.usual_secs(i as usize))),
                Lens::Machines => n.sw.zip(cat).map_or(0, |(i, c)| c.sw(i as usize).archs.len().min(3) as u8),
                Lens::Origin => {
                    if sc.planned.get(k).copied().unwrap_or(false) {
                        return 0;
                    }
                    let rows = prov.as_ref().map_or(&[][..], |b| b.of(prov_lang(n.layer), &n.label));
                    let came = |how: &str| rows.iter().any(|r| r.how == how);
                    if came("external") {
                        4
                    } else if matches!(n.layer, Layer::EasyBuild | Layer::Prefix) && n.sw.is_some() {
                        if n.layer == Layer::EasyBuild && patches.as_ref().and_then(|b| b.mark(&n.label)).is_some() { 3 } else { 2 }
                    } else if came("built") {
                        2
                    } else if came("pure") {
                        1
                    } else {
                        0
                    }
                }
            })
            .collect();
        self.map.classes = Some((key, v.clone()));
        v
    }

    /// The bar's controls while the Map is on: what the shade says, and the
    /// way back out of an opened layer.
    pub(super) fn map_bar(&mut self, ui: &mut egui::Ui, compact: bool) {
        if let Some(l) = self.map.open {
            if theme::tool(ui, "‹ All layers", "the whole stack again (Esc)").clicked() {
                self.map.open = None;
            }
            ui.label(RichText::new(l.label()).size(12.5).strong().color(theme::text_strong()));
            if compact {
                return;
            }
            theme::tool_sep(ui);
        }
        ui.add(egui::Label::new(RichText::new("Shade").size(12.0).color(theme::text())).extend());
        self.lens_pick(ui);
    }

    /// What the shade says, to choose: in the bar, or on a phone at the head
    /// of the key.
    fn lens_pick(&mut self, ui: &mut egui::Ui) {
        let now = Lens::ALL.iter().find(|l| l.0 == self.map.lens).map_or("", |l| l.1);
        egui::ComboBox::from_id_salt("atlas-lens").width(150.0).selected_text(RichText::new(now).size(12.0)).show_ui(ui, |ui| {
            for (l, name, tip) in Lens::ALL {
                if ui.selectable_label(self.map.lens == l, name).on_hover_text(tip).clicked() && self.map.lens != l {
                    self.map.lens = l;
                    self.map.only = None;
                }
            }
        });
    }

    pub(super) fn map_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cat: Option<&Catalog>) -> Option<Act> {
        let full = ui.max_rect();
        let w = self.weigh()?;
        let classes = self.classes(cat, &w);
        let compact = full.width() < 760.0;
        ui.painter().rect_filled(full, 0, theme::bg().gamma_multiply(0.86));
        let picked = match self.focus() {
            Focus::Node(n) => Some(n),
            _ => None,
        };
        // The key along the foot, then the map over it.
        let foot = self.map_key(ui, full.shrink2(egui::vec2(10.0, 6.0)), &classes, compact);
        let view = Rect::from_min_max(full.min + egui::vec2(10.0, 8.0), Pos2::new(full.right() - 10.0, foot - 6.0));
        // Six layers need this much to be read: in a shorter window (a phone
        // on its side) the map keeps it and scrolls.
        let tall = view.height().max(if self.map.open.is_some() { 160.0 } else { 400.0 });
        if ui.rect_contains_pointer(view) {
            self.map.scroll -= ctx.input(|i| i.smooth_scroll_delta.y);
        }
        self.map.scroll = (self.map.scroll - self.map.drag).clamp(0.0, tall - view.height());
        self.map.drag = 0.0;
        let rect = Rect::from_min_size(view.min - egui::vec2(0.0, self.map.scroll.round()), egui::vec2(view.width(), tall));
        if self.map.open.is_some_and(|l| self.scene.as_ref().is_some_and(|s| s.counts.get(&l).copied().unwrap_or(0) == 0 && !s.nodes.iter().any(|n| n.layer == l))) {
            self.map.open = None;
        }
        let at = (rect, self.map.open, w.key);
        if self.map.laid.as_ref().is_none_or(|l| l.at != at) {
            self.map.laid = self.scene.as_ref().map(|sc| lay(sc, &w.resting, rect, self.map.open, w.key));
        }
        if let Some(n) = picked {
            if self.map.reach.as_ref().is_none_or(|r| (r.0, r.1) != (n, w.key)) {
                self.map.reach = Some((n, w.key, w.graph.hops(n, false), w.graph.hops(n, true)));
            }
        }
        let resp = ui.interact(view, ui.id().with("atlas-map"), if tall > view.height() { Sense::click_and_drag() } else { Sense::click() });
        self.map.drag = resp.drag_delta().y;
        let q = self.search.trim().to_lowercase();
        let sc = self.scene.as_ref()?;
        let laid = self.map.laid.as_ref()?;
        let of = self.map.lens.classes().len();
        let reach = self.map.reach.as_ref().filter(|r| Some(r.0) == picked);

        // ── the tiles, one mesh, made again only when what they say changes ─
        let key: MeshKey = (rect, self.map.open, w.key, self.map.lens, self.map.only, picked, q.clone(), theme::current(), self.map.classes.as_ref().is_some_and(|c| c.0 .3 && c.0 .4));
        if self.map.mesh.as_ref().is_none_or(|m| m.0 != key) {
            let mut m = egui::Mesh::default();
            m.reserve_vertices(laid.tiles.len() * 4);
            m.reserve_triangles(laid.tiles.len() * 2);
            for &(k, r) in &laid.tiles {
                let k = k as usize;
                let n = &sc.nodes[k];
                let class = classes[k];
                let mut c = shade(sc.tint(n), class, of);
                if let Some((p, _, under, over)) = reach {
                    c = if k as u32 == *p {
                        theme::text_strong()
                    } else if under[k] != FAR {
                        mix(sc.tint(n), theme::text_strong(), 0.62)
                    } else if over[k] != FAR {
                        mix(theme::bg(), sc.tint(n), 0.72)
                    } else {
                        mix(theme::bg(), theme::surface_hi(), 0.55)
                    };
                } else if self.map.only.is_some_and(|o| o != class) || (!q.is_empty() && !n.label.to_lowercase().contains(&q)) {
                    c = mix(theme::bg(), theme::surface_hi(), 0.5);
                }
                // A hairline between tiles while there is room for one.
                let gap = if r.width().min(r.height()) > 5.0 { 0.75 } else { 0.25 };
                m.add_colored_rect(r.shrink(gap), c);
            }
            self.map.mesh = Some((key, Arc::new(m)));
        }
        let p = ui.painter_at(view.expand(2.0));
        if let Some((_, m)) = &self.map.mesh {
            p.add(egui::Shape::mesh(m.clone()));
        }

        // ── names: on the tiles with room for them ─────────────────────────
        let dimmed = |k: usize| match reach {
            Some((n, _, under, over)) => k as u32 != *n && under[k] == FAR && over[k] == FAR,
            None => self.map.only.is_some_and(|o| o != classes[k]) || (!q.is_empty() && !sc.nodes[k].label.to_lowercase().contains(&q)),
        };
        for &(k, r) in &laid.tiles {
            if r.width() < 30.0 || r.height() < 12.5 {
                continue;
            }
            let k = k as usize;
            let n = &sc.nodes[k];
            let name = short(n);
            let ink = if dimmed(k) {
                theme::hush()
            } else {
                let c = match reach {
                    Some((x, _, under, _)) if k as u32 == *x || under[k] != FAR => mix(sc.tint(n), theme::text_strong(), 0.62),
                    Some(_) => mix(theme::bg(), sc.tint(n), 0.72),
                    None => shade(sc.tint(n), classes[k], of),
                };
                ink_on(c)
            };
            let rests = (w.resting[k] > 0).then(|| thousands(w.resting[k]));
            treemap::label(&p, r, name, rests.as_deref(), ink);
        }

        // ── each block's name and count ────────────────────────────────────
        let pointer = resp.hover_pos();
        let mut open_layer = None;
        for b in laid.blocks.iter().filter(|b| b.head.height() > 0.0) {
            let hot = pointer.is_some_and(|q| b.head.contains(q));
            let head = p.with_clip_rect(b.head.intersect(view));
            let c = b.layer.color();
            head.rect_filled(Rect::from_min_size(b.head.left_center() + egui::vec2(0.0, -4.0), egui::vec2(3.0, 9.0)), 1, c);
            // "Python packages" is "Python" where there is not the room.
            let short = b.name.trim_end_matches(" packages").trim_end_matches(" crates");
            let name = if b.head.width() < 150.0 { short } else { b.name.as_str() };
            let g = head.text(b.head.left_center() + egui::vec2(8.0, 0.0), Align2::LEFT_CENTER, name, theme::display(12.5), theme::text_strong());
            let mut said = thousands(b.n as u32);
            if self.map.open.is_none() && hot {
                said.push_str("  ·  open this layer");
            } else if self.map.open.is_none() && b.head.width() > 560.0 {
                said.push_str(&format!("  ·  {}", b.layer.place()));
            }
            let said = head.layout_no_wrap(said, FontId::proportional(12.0), theme::text());
            if g.right() + 8.0 + said.size().x <= b.head.right() {
                head.galley(egui::pos2(g.right() + 8.0, b.head.center().y - said.size().y / 2.0), said, theme::text());
            }
            if hot && self.map.open.is_none() {
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
                if resp.clicked() {
                    open_layer = Some(b.layer);
                }
            }
            let _ = b.rect;
        }

        // ── the pointer: the tile under it, named, with its numbers ────────
        let hit = pointer.and_then(|q| laid.tiles.iter().find(|t| t.1.contains(q)).copied());
        let outline = |r: Rect, wide: f32| p.rect_stroke(r.expand(1.0), 1, Stroke::new(wide, theme::text_strong()), egui::StrokeKind::Outside);
        if let Some((_, r)) = picked.and_then(|n| laid.tiles.iter().find(|t| t.0 == n)) {
            outline(*r, 2.5);
        }
        if let Some((k, r)) = hit.filter(|h| Some(h.0) != picked) {
            outline(r, 1.5);
            ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            let n = &sc.nodes[k as usize];
            let lines = facts(sc, &w, k, cat);
            let class = self.map.lens.classes()[classes[k as usize] as usize];
            let lens = Lens::ALL.iter().find(|l| l.0 == self.map.lens).map_or("", |l| l.1);
            egui::Tooltip::always_open(ctx.clone(), ui.layer_id(), egui::Id::new("atlas-map-tip"), egui::PopupAnchor::Pointer).show(|ui| {
                ui.set_max_width(320.0);
                ui.label(RichText::new(&n.label).size(14.0).strong().color(theme::text_strong()));
                ui.label(RichText::new(if n.group.is_empty() { n.layer.label().to_owned() } else { format!("{} · {}", n.layer.label(), n.group) }).size(12.0));
                for l in lines {
                    ui.label(RichText::new(l).size(12.5).color(theme::text()));
                }
                if self.map.lens != Lens::Rests {
                    ui.label(RichText::new(format!("{lens}: {class}")).size(12.5).color(theme::text()));
                }
            });
        }
        let clicked = resp.clicked();
        let card_at = picked.and_then(|n| laid.tiles.iter().find(|t| t.0 == n)).map(|t| t.1.center());
        if let Some(l) = open_layer {
            // A pick that has nothing to do with the layer would only dim it.
            let touches = reach.is_some_and(|(_, _, under, over)| sc.nodes.iter().enumerate().any(|(k, n)| n.layer == l && (under[k] != FAR || over[k] != FAR)));
            self.map.open = Some(l);
            if picked.is_some() && !touches {
                self.trail.clear();
                self.aim();
            }
        } else if clicked {
            match hit {
                Some((k, _)) if picked != Some(k) => {
                    self.go(Focus::Node(k));
                    // The short card, not Space's long one: it would hide the map.
                    self.panel = Panel::Bar;
                }
                _ => {
                    self.trail.clear();
                    self.aim();
                }
            }
        }
        if ctx.memory(|m| m.focused().is_none()) && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            if picked.is_some() {
                self.back();
            } else {
                self.map.open = None;
            }
        }
        let n = picked?;
        // Out of the way of the tile it is about: the other side of the map.
        let rect = view;
        let cw = if compact { rect.width() } else { 330.0 };
        let left = card_at.is_some_and(|c| c.x > rect.center().x);
        if self.panel == Panel::Full {
            let r = Rect::from_min_max(Pos2::new(if compact || left { rect.left() } else { rect.right() - 360.0 }, rect.top()), Pos2::new(if compact { rect.right() } else if left { rect.left() + 360.0 } else { rect.right() }, rect.bottom()));
            ui.painter().rect_filled(if compact { r.with_min_y(rect.center().y) } else { r }, theme::WIN_RADIUS as f32, theme::surface());
            return self.card(ui, if compact { r.with_min_y(rect.center().y) } else { r }, n, cat);
        }
        let low = card_at.is_some_and(|c| c.y > rect.center().y);
        let h = 176.0;
        let y = if low { rect.top() + HEAD } else { rect.bottom() - h };
        let r = Rect::from_min_size(Pos2::new(if left || compact { rect.left() } else { rect.right() - cw }, y), egui::vec2(cw, h));
        self.map_card(ui, r, n, &w, cat);
        None
    }

    /// The picked tile in a few lines, with the ways on from it.
    fn map_card(&mut self, ui: &mut egui::Ui, rect: Rect, n: u32, w: &Weighed, cat: Option<&Catalog>) {
        let Some(sc) = &self.scene else { return };
        let Some(nd) = sc.nodes.get(n as usize) else { return };
        let (name, color, kind) = (nd.label.clone(), sc.tint(nd), if nd.group.is_empty() { nd.layer.label().to_owned() } else { format!("{} · {}", nd.layer.label(), nd.group) });
        let lines = facts(sc, w, n, cat);
        let (mut trace, mut details, mut close) = (false, false, false);
        // Solid: the tiles under it have names of their own.
        ui.painter().rect_filled(rect, theme::WIN_RADIUS as f32, theme::surface());
        Self::window(ui, rect, "atlas-map-card", |ui| {
            ui.spacing_mut().item_spacing.y = 4.0;
            ui.horizontal(|ui| {
                let (r, _) = ui.allocate_exact_size(egui::vec2(10.0, 10.0), Sense::hover());
                ui.painter().rect_filled(r, 2, color);
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    close = bar::button(ui, &crate::ui::kit::icons::ctl::CLOSE, bar::Weight::Icon).clicked();
                    ui.with_layout(egui::Layout::left_to_right(egui::Align::Center), |ui| {
                        ui.add(egui::Label::new(RichText::new(&name).font(theme::display(17.0)).color(theme::text_strong())).truncate());
                    });
                });
            });
            ui.add(egui::Label::new(RichText::new(kind).size(12.5).color(theme::text())).truncate());
            for l in lines {
                ui.add(egui::Label::new(RichText::new(l).size(13.0).color(theme::text())).truncate());
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                trace = ui.add(theme::primary_button("Trace it")).on_hover_text("what it stands on down to the kernel, and everything a change to it reaches").clicked();
                details = ui.button("Details").on_hover_text("versions, patches, sources, build records").clicked();
            });
        });
        if trace {
            self.sight = Sight::Trace;
        }
        if details {
            self.panel = Panel::Full;
        }
        if close {
            self.trail.clear();
            self.aim();
        }
    }

    /// The key: each class of the lens with its fill and how many. A click
    /// picks one out. Returns the y it starts at.
    fn map_key(&mut self, ui: &mut egui::Ui, within: Rect, classes: &[u8], compact: bool) -> f32 {
        let Some(sc) = &self.scene else { return within.bottom() };
        let names = self.map.lens.classes();
        let mut counts = vec![0u32; names.len()];
        for (n, &c) in sc.nodes.iter().zip(classes) {
            if in_map(n.layer) && self.map.open.is_none_or(|l| l == n.layer) {
                counts[c as usize] += 1;
            }
        }
        let tint = self.map.open.map_or(theme::primary(), Layer::color);
        let lit = matches!(self.focus(), Focus::Node(_));
        let picks: Vec<(String, Color32, Option<u8>)> = if lit {
            vec![
                ("the one picked".into(), theme::text_strong(), None),
                ("what it stands on".into(), mix(tint, theme::text_strong(), 0.62), None),
                ("what stands on it".into(), mix(theme::bg(), tint, 0.72), None),
                ("not touched".into(), mix(theme::bg(), theme::surface_hi(), 0.55), None),
            ]
        } else {
            names.iter().enumerate().filter(|(c, _)| counts[*c] > 0).map(|(c, n)| (format!("{n}  {}", thousands(counts[c])), shade(tint, c as u8, names.len()), Some(c as u8))).collect()
        };
        // Rows from the foot up, as many as the width needs.
        let font = FontId::proportional(12.5);
        let lead = if lit || compact { "" } else { Lens::ALL.iter().find(|l| l.0 == self.map.lens).map_or("", |l| l.1) };
        let mut x = 0.0;
        let mut row = 0;
        let mut spots = Vec::new();
        let lead_g = ui.painter().layout_no_wrap(lead.to_owned(), theme::display(12.5), theme::text_strong());
        if !lead.is_empty() {
            x = lead_g.size().x + 14.0;
        }
        if compact && !lit {
            // The choice has a row to itself, over the classes.
            row = 1;
        }
        for (t, c, k) in picks {
            let g = ui.painter().layout_no_wrap(t, font.clone(), theme::text());
            let w = g.size().x + 34.0;
            if x + w > within.width() && x > 0.0 {
                (x, row) = (0.0, row + 1);
            }
            spots.push((x, row, w, g, c, k));
            x += w;
        }
        let top = within.bottom() - 22.0 * (row + 1) as f32;
        ui.painter().galley(Pos2::new(within.left(), top + 11.0 - lead_g.size().y / 2.0), lead_g, theme::text_strong());
        for (x, row, w, g, c, k) in spots {
            let r = Rect::from_min_size(Pos2::new(within.left() + x, top + 22.0 * row as f32), egui::vec2(w - 6.0, 22.0));
            let swatch = Rect::from_center_size(Pos2::new(r.left() + 10.0, r.center().y), egui::vec2(13.0, 13.0));
            let on = k.is_some() && self.map.only == k;
            if let Some(k) = k {
                let resp = ui.interact(r, ui.id().with(("atlas-key", k)), Sense::click()).on_hover_text(if on { "show every tile again" } else { "only these" });
                if on || resp.hovered() {
                    ui.painter().rect_filled(r, 4, theme::surface_hi());
                }
                if resp.clicked() {
                    self.map.only = if on { None } else { Some(k) };
                }
            }
            ui.painter().rect_filled(swatch, 2, c);
            ui.painter().rect_stroke(swatch, 2, Stroke::new(1.0, theme::text().gamma_multiply(0.5)), egui::StrokeKind::Inside);
            ui.painter().galley(Pos2::new(r.left() + 22.0, r.center().y - g.size().y / 2.0), g, theme::text());
            if on {
                theme::selected_bar(ui.painter(), r);
            }
        }
        if compact && !lit {
            let mut head = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(Pos2::new(within.left(), top - 4.0), egui::vec2(within.width(), 24.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
            self.lens_pick(&mut head);
        }
        top
    }
}

/// A node's name without what its layer already says: Gentoo's category, and
/// the `env/` every environment's module begins with.
pub(super) fn short(n: &Node) -> &str {
    match n.layer {
        Layer::Prefix => n.label.rsplit('/').next().unwrap_or(&n.label),
        _ => n.label.strip_prefix("env/").unwrap_or(&n.label),
    }
}

/// A node's numbers in words: the Map's tip and card say the same.
pub(super) fn facts(sc: &Scene, w: &Weighed, k: u32, cat: Option<&Catalog>) -> Vec<String> {
    let k = k as usize;
    let direct = w.graph.down[k].len() as u32;
    let mut out = vec![match (w.resting[k], direct) {
        (0, _) => "Nothing rests on it".to_owned(),
        (a, d) if a == d => format!("{} rest on it", thousands(a)),
        (a, d) => format!("{} rest on it, {} of them directly", thousands(a), thousands(d)),
    }];
    let below = w.graph.up[k].len() as u32;
    out.push(if below == 0 { "Stands on nothing else here".to_owned() } else { format!("Built directly on {}", thousands(below)) });
    if let Some(s) = sc.nodes[k].sw.zip(cat).and_then(|(i, c)| c.usual_secs(i as usize)) {
        out.push(format!("Usually builds in {}", crate::ui::software::fmt_dur(s)));
    }
    out
}

pub(super) fn thousands(n: u32) -> String {
    crate::ui::software::thousands(n as usize)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_class_of_a_lens_has_a_name_and_steps_in_lightness() {
        let lum = |c: Color32| 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32;
        for (l, ..) in Lens::ALL {
            let of = l.classes().len();
            for layer in [Layer::R, Layer::Python, Layer::Rust, Layer::EasyBuild, Layer::Prefix] {
                let v: Vec<f32> = (0..of as u8).map(|c| lum(shade(layer.color(), c, of))).collect();
                assert!(v.windows(2).all(|p| (p[1] - p[0]).abs() > 8.0), "{l:?} on {layer:?}: {v:?}");
            }
        }
        assert_eq!(class_of_count(1000), 4);
        assert_eq!(class_of_secs(Some(3600)), 4);
    }
}

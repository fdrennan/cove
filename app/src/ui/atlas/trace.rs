//! The Atlas's Trace: one piece of the stack in the middle, what it stands on
//! to the left layer by layer down to the kernel, and what stands on it to
//! the right by how many steps away (operator, 2026-12-23). It answers the two
//! questions a regulated team asks of a system: what is this made of, and
//! what does a change to it reach. Every row is a node of the scene and
//! every line one of its edges.

use super::map::{facts, short, thousands, Weighed};
use super::*;
use crate::catalog::graph::FAR;

/// One column: a heading and its nodes, most rested-on first.
struct Column {
    title: String,
    nodes: Vec<u32>,
}

/// The columns either side of `n`, laid out once per pick.
pub(super) struct Traced {
    key: (u32, u64, usize),
    left: Vec<Column>,
    right: Vec<Column>,
    /// The applications that have it: they work in an environment that
    /// holds it, or stand on it.
    apps: Vec<u32>,
    /// The recorded build time of everything that stands on it: seconds,
    /// and how many of them have one.
    rebuild: (i64, u32),
    /// Each column's scroll, in rows.
    at: Vec<f32>,
}

/// Steps to the right told apart; what is further shares the last column.
const STEPS: u16 = 3;
const ROW: f32 = 24.0;

fn trace(sc: &Scene, w: &Weighed, n: u32, cat: Option<&Catalog>) -> Traced {
    let (under, over) = (w.graph.hops(n, false), w.graph.hops(n, true));
    let ks = |f: &dyn Fn(usize) -> bool| -> Vec<u32> {
        let mut v: Vec<u32> = (0..sc.nodes.len() as u32).filter(|&k| k != n && f(k as usize)).collect();
        v.sort_by_key(|&k| (std::cmp::Reverse(w.resting[k as usize]), k));
        v
    };
    // The layers under it, the kernel furthest left.
    let mut left = Vec::new();
    for l in [Layer::Kernel, Layer::Prefix, Layer::EasyBuild, Layer::Env, Layer::Combo, Layer::Julia, Layer::Rust, Layer::Python, Layer::R, Layer::Host, Layer::Route, Layer::Edge, Layer::Domain] {
        let mut v = ks(&|k| under[k] != FAR && sc.nodes[k].layer == l);
        // Nearest first here: what it is built on directly heads its layer.
        v.sort_by_key(|&k| (under[k as usize], std::cmp::Reverse(w.resting[k as usize])));
        if !v.is_empty() {
            left.push(Column { title: l.label().to_owned(), nodes: v });
        }
    }
    let app = |k: usize| sc.nodes[k].layer == Layer::Domain;
    let mut right = Vec::new();
    for h in 1..=STEPS + 1 {
        let v = ks(&|k| !app(k) && over[k] != FAR && if h > STEPS { over[k] > STEPS } else { over[k] == h });
        if !v.is_empty() {
            let title = match h {
                1 => "Directly on it".to_owned(),
                h if h > STEPS => format!("{h} or more steps"),
                h => format!("{h} steps"),
            };
            right.push(Column { title, nodes: v });
        }
    }
    // Being in an environment is an edge toward the environment, so what
    // works there is not found by walking on from the package.
    let mut holds: std::collections::HashSet<u32> = sc.up[n as usize].iter().map(|&e| &sc.edges[e as usize]).filter(|e| e.rel == Rel::Member).map(|e| e.to).collect();
    let mut q: Vec<u32> = holds.iter().copied().collect();
    while let Some(k) = q.pop() {
        for e in sc.down[k as usize].iter().map(|&e| &sc.edges[e as usize]).filter(|e| matches!(e.rel, Rel::Joins | Rel::Works)) {
            if holds.insert(e.from) {
                q.push(e.from);
            }
        }
    }
    let apps = ks(&|k| app(k) && (over[k] != FAR || holds.contains(&(k as u32))));
    let mut rebuild = (0i64, 0u32);
    for k in (0..sc.nodes.len()).filter(|&k| over[k] != FAR && k as u32 != n) {
        if let Some(s) = sc.nodes[k].sw.zip(cat).and_then(|(i, c)| c.usual_secs(i as usize)) {
            rebuild = (rebuild.0 + s, rebuild.1 + 1);
        }
    }
    let cols = left.len() + right.len() + 1;
    Traced { key: (n, sc.key, sc.nodes.len()), left, right, apps, rebuild, at: vec![0.0; cols + 1] }
}

impl Atlas {
    pub(super) fn trace_ui(&mut self, ui: &mut egui::Ui, ctx: &egui::Context, cat: Option<&Catalog>) -> Option<Act> {
        let full = ui.max_rect();
        ui.painter().rect_filled(full, 0, theme::bg().gamma_multiply(0.86));
        let w = self.weigh()?;
        let compact = full.width() < 760.0;
        let Focus::Node(n) = self.focus() else {
            self.trace_start(ui, full.shrink(if compact { 12.0 } else { 24.0 }), &w);
            return None;
        };
        let sc = self.scene.as_ref()?;
        let key = (n, sc.key, sc.nodes.len());
        if self.traced.as_ref().is_none_or(|t| t.key != key) {
            self.traced = Some(trace(sc, &w, n, cat));
        }
        let t = self.traced.as_mut()?;
        let nd = sc.nodes.get(n as usize)?;
        let mut go = None;

        // ── the answer first, in words ─────────────────────────────────────
        let inner = full.shrink2(egui::vec2(14.0, 10.0));
        let mut head = ui.new_child(UiBuilder::new().max_rect(inner.with_max_y(inner.top() + 100.0)).layout(egui::Layout::top_down(egui::Align::Min)));
        head.horizontal(|ui| {
            ui.add(egui::Label::new(RichText::new(&nd.label).font(theme::display(22.0)).color(theme::text_strong())).truncate());
            ui.label(RichText::new(nd.layer.label()).size(13.0).color(theme::text()));
        });
        let rest = w.resting[n as usize];
        let under: usize = t.left.iter().map(|c| c.nodes.len()).sum();
        let mut said = if rest == 0 {
            "Nothing else here is built on it, so a change to it stops at it.".to_owned()
        } else {
            format!("A change to it reaches {} {}", thousands(rest), if rest == 1 { "other." } else { "others." })
        };
        if t.rebuild.1 > 0 {
            said.push_str(&format!(" {} of them have a recorded build time, {} in all.", thousands(t.rebuild.1), crate::ui::software::fmt_dur(t.rebuild.0)));
        }
        if !t.apps.is_empty() {
            said.push_str(&format!(" {} {} it.", t.apps.len(), if t.apps.len() == 1 { "application has" } else { "applications have" }));
        }
        said.push_str(&format!(" It stands on {}.", thousands(under as u32)));
        head.add(egui::Label::new(RichText::new(said).size(13.5).color(theme::text())).wrap());
        let top = head.min_rect().bottom() + 10.0;

        // ── the columns ────────────────────────────────────────────────────
        // A phone has room for the two sides, not every layer of them.
        let merged;
        let (left, right): (Vec<&Column>, Vec<&Column>) = if compact {
            let one = |cs: &[Column], title: &str| Column { title: title.to_owned(), nodes: cs.iter().flat_map(|c| c.nodes.iter().copied()).collect() };
            let mut l: Vec<&Column> = t.left.iter().collect();
            l.reverse();
            merged = (Column { title: "Stands on".into(), nodes: l.iter().flat_map(|c| c.nodes.iter().copied()).collect() }, one(&t.right, "Rests on it"));
            (vec![&merged.0], vec![&merged.1])
        } else {
            (t.left.iter().collect(), t.right.iter().collect())
        };
        let apps = Column { title: "Applications with it".into(), nodes: t.apps.clone() };
        let mut cols: Vec<Option<&Column>> = left.iter().map(|c| Some(*c)).collect();
        let centre = cols.len();
        if !compact {
            cols.push(None);
        }
        cols.extend(right.iter().filter(|c| !c.nodes.is_empty()).map(|c| Some(*c)));
        if !apps.nodes.is_empty() && !compact {
            cols.push(Some(&apps));
        }
        let area = Rect::from_min_max(Pos2::new(inner.left(), top), inner.max);
        let gap = if compact { 10.0 } else { (area.width() * 0.028).clamp(18.0, 48.0) };
        let cw = ((area.width() - gap * (cols.len() - 1) as f32) / cols.len() as f32).min(230.0);
        let used = cw * cols.len() as f32 + gap * (cols.len() - 1) as f32;
        let x0 = area.left() + (area.width() - used) / 2.0;
        let body = area.with_min_y(area.top() + 26.0);
        let rows = (body.height() / ROW).floor().max(1.0);
        t.at.resize(cols.len().max(t.at.len()), 0.0);
        let mut place: HashMap<u32, Rect> = HashMap::new();
        let mut drawn: Vec<(u32, Rect, usize)> = Vec::new();
        for (i, c) in cols.iter().enumerate() {
            let x = x0 + i as f32 * (cw + gap);
            let col = Rect::from_min_size(Pos2::new(x, body.top()), egui::vec2(cw, body.height()));
            let Some(c) = c else {
                let r = Rect::from_center_size(Pos2::new(col.center().x, body.center().y.min(body.top() + 220.0)), egui::vec2(cw, 46.0));
                place.insert(n, r);
                continue;
            };
            let p = ui.painter_at(col.with_min_y(area.top()));
// The count whole, whatever becomes of the words: a clipped number
            // is another number.
            let count = p.layout_no_wrap(thousands(c.nodes.len() as u32), theme::display(12.5), theme::text_strong());
            let mut job = egui::text::LayoutJob::simple_singleline(c.title.clone(), theme::display(12.5), theme::text_strong());
            job.wrap = egui::text::TextWrapping::truncate_at_width((cw - count.size().x - 6.0).max(10.0));
            let words = p.layout_job(job);
            let y = area.top() + 9.0 - words.size().y / 2.0;
            let after = x + words.size().x + 6.0;
            p.galley(Pos2::new(x, y), words, theme::text_strong());
            p.galley(Pos2::new(after, y), count, theme::text_strong());
            let most = (c.nodes.len() as f32 - rows).max(0.0);
            let hover = ui.rect_contains_pointer(col);
            if hover && most > 0.0 {
                t.at[i] -= ctx.input(|s| s.smooth_scroll_delta.y) / ROW;
            }
            t.at[i] = t.at[i].clamp(0.0, most);
            // Few rows stand level with the middle, so their lines are short.
            let lead = if (c.nodes.len() as f32) < rows { ((body.center().y.min(body.top() + 220.0) - body.top()) - c.nodes.len() as f32 * ROW / 2.0).max(0.0) } else { 0.0 };
            let first = t.at[i].floor() as usize;
            for (j, &k) in c.nodes.iter().enumerate().skip(first).take(rows as usize + 1) {
                let y = body.top() + lead + (j as f32 - t.at[i]) * ROW;
                let r = Rect::from_min_size(Pos2::new(x, y), egui::vec2(cw, ROW - 3.0));
                if r.bottom() <= body.bottom() && r.top() >= body.top() - 1.0 {
                    place.insert(k, r);
                    drawn.push((k, r, i));
                }
            }
            if most > 0.0 {
                let track = Rect::from_min_max(Pos2::new(col.right() + 2.0, body.top()), Pos2::new(col.right() + 5.0, body.top() + rows * ROW - 3.0));
                let h = (track.height() * rows / c.nodes.len() as f32).max(18.0);
                let y = track.top() + (track.height() - h) * t.at[i] / most;
                ui.painter().rect_filled(track, 1, theme::surface_hi());
                ui.painter().rect_filled(Rect::from_min_size(Pos2::new(track.left(), y), egui::vec2(3.0, h)), 1, theme::muted());
            }
        }
        // Rows first as controls, so the lines know what is under the pointer.
        let mut hot = None;
        let mut says = Vec::with_capacity(drawn.len());
        for &(k, r, i) in &drawn {
            let resp = ui.interact(r, ui.id().with(("trace", i, k)), Sense::click());
            if resp.hovered() {
                hot = Some(k);
                ctx.set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            if resp.clicked() {
                go = Some(k);
            }
            says.push(resp);
        }
        // ── the lines: every edge between two rows on screen ───────────────
        let p = ui.painter_at(area);
        if !compact {
            let line = |a: Rect, b: Rect, c: Color32, wide: f32| {
                let (a, b) = if a.left() < b.left() { (a, b) } else { (b, a) };
                if b.left() <= a.right() {
                    return;
                }
                let (s, e) = (a.right_center(), b.left_center());
                let dx = ((e.x - s.x) * 0.5).max(12.0);
                p.add(egui::epaint::CubicBezierShape::from_points_stroke([s, s + egui::vec2(dx, 0.0), e - egui::vec2(dx, 0.0), e], false, Color32::TRANSPARENT, Stroke::new(wide, c)));
            };
            let mut seen: Vec<u32> = place.keys().copied().collect();
            seen.sort_unstable();
            for pass in [false, true] {
                for &k in &seen {
                    for &x in &w.graph.up[k as usize] {
                        let (Some(&a), Some(&b)) = (place.get(&k), place.get(&x)) else { continue };
                        let touched = match hot {
                            Some(h) => k == h || x == h,
                            None => k == n || x == n,
                        };
                        if touched == pass {
                            let c = sc.tint(&sc.nodes[x as usize]);
                            line(a, b, if touched { c } else { c.gamma_multiply(if hot.is_some() { 0.10 } else { 0.22 }) }, if touched { 1.6 } else { 0.8 });
                        }
                    }
                }
            }
        }
        // ── the rows over them ─────────────────────────────────────────────
        let most = (w.resting.iter().copied().max().unwrap_or(1).max(1) as f32).ln_1p();
        for (&(k, r, _), resp) in drawn.iter().zip(says) {
            let nd = &sc.nodes[k as usize];
            let c = sc.tint(nd);
            let near = hot.is_none_or(|h| h == k || w.graph.up[h as usize].contains(&k) || w.graph.up[k as usize].contains(&h));
            p.rect_filled(r, 4, mix_bg(theme::surface_hi(), if hot == Some(k) { 1.0 } else { 0.75 }));
            // How much rests on it, as a length: the row's own bar.
            let f = (w.resting[k as usize] as f32).ln_1p() / most;
            p.rect_filled(r.with_max_x(r.left() + 3.0 + (r.width() - 3.0) * f), 4, mix_bg(c, if near { 0.42 } else { 0.16 }));
            p.rect_filled(r.with_max_x(r.left() + 3.0), 1, c);
            let ink = if near { theme::text_strong() } else { theme::muted() };
            let count = if w.resting[k as usize] > 0 { thousands(w.resting[k as usize]) } else { String::new() };
            let g = p.text(r.right_center() - egui::vec2(6.0, 0.0), Align2::RIGHT_CENTER, count, FontId::proportional(11.5), ink);
            let mut job = egui::text::LayoutJob::simple_singleline(short(nd).to_owned(), FontId::proportional(12.5), ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width((g.left() - r.left() - 14.0).max(20.0));
            let g = p.layout_job(job);
            p.galley(Pos2::new(r.left() + 9.0, r.center().y - g.size().y / 2.0), g, ink);
            resp.on_hover_ui(|ui| {
                ui.label(RichText::new(&nd.label).size(14.0).strong().color(theme::text_strong()));
                for l in facts(sc, &w, k, cat) {
                    ui.label(RichText::new(l).size(12.5).color(theme::text()));
                }
            });
        }
        if let Some(&r) = place.get(&n).filter(|_| !compact && cols.get(centre).is_some_and(Option::is_none)) {
            let c = sc.tint(nd);
            p.rect_filled(r, 7, theme::text_strong());
            p.rect_stroke(r, 7, Stroke::new(3.0, c), egui::StrokeKind::Outside);
            let ink = theme::bg();
            let mut job = egui::text::LayoutJob::simple_singleline(nd.label.clone(), theme::display(15.0), ink);
            job.wrap = egui::text::TextWrapping::truncate_at_width(r.width() - 12.0);
            let g = p.layout_job(job);
            p.galley(r.center() - g.size() / 2.0, g, ink);
        }
        if let Some(k) = go {
            self.go(Focus::Node(k));
        }
        if ctx.memory(|m| m.focused().is_none()) && ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            self.back();
        }
        None
    }

    /// Nothing picked yet: the pieces the most rests on, to start from.
    fn trace_start(&mut self, ui: &mut egui::Ui, rect: Rect, w: &Weighed) {
        let Some(sc) = &self.scene else { return };
        let mut go = None;
        let mut ui = ui.new_child(UiBuilder::new().max_rect(rect).layout(egui::Layout::top_down(egui::Align::Min)));
        ui.add(egui::Label::new(RichText::new("Pick something to trace").font(theme::display(22.0)).color(theme::text_strong())).wrap());
        ui.add(egui::Label::new(RichText::new("Find any package above, or start with one of these, the most relied on in each layer. The number is how many others rest on it.").size(13.5).color(theme::text())).wrap());
        ui.add_space(12.0);
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(&mut ui, |ui| {
            for l in [Layer::R, Layer::Python, Layer::Julia, Layer::Rust, Layer::EasyBuild, Layer::Prefix] {
                let mut v: Vec<u32> = (0..sc.nodes.len() as u32).filter(|&k| sc.nodes[k as usize].layer == l).collect();
                if v.is_empty() {
                    continue;
                }
                v.sort_by_key(|&k| std::cmp::Reverse(w.resting[k as usize]));
                ui.label(RichText::new(l.label()).font(theme::display(13.5)).color(theme::text_strong()));
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = egui::vec2(6.0, 6.0);
                    for &k in v.iter().take(8) {
                        let t = format!("{}  {}", sc.nodes[k as usize].label, thousands(w.resting[k as usize]));
                        if ui.add(egui::Button::new(RichText::new(t).size(13.0).color(theme::text_strong())).fill(mix_bg(l.color(), 0.30)).stroke(Stroke::new(1.0, l.color())).corner_radius(6)).clicked() {
                            go = Some(k);
                        }
                    }
                });
                ui.add_space(10.0);
            }
        });
        if let Some(k) = go {
            self.go(Focus::Node(k));
        }
    }
}

/// `c` at strength `f` over the ground.
fn mix_bg(c: Color32, f: f32) -> Color32 {
    let b = theme::bg();
    let m = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * f).round() as u8;
    Color32::from_rgb(m(b.r(), c.r()), m(b.g(), c.g()), m(b.b(), c.b()))
}

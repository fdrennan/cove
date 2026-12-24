//! Builds, first thing: how the building is going, before any of its history
//! (operator, 2026-12-23: "Atlas and builds have been the least worked on").
//! Five answers, all from the catalog: what is compiling and how much was
//! built lately; what is broken, on which machine; what was built each day;
//! where the machine time goes; and what a rebuild of everything has to wait
//! for. Curves, Timeline, Queue and Logs are the ways on from it.

use super::*;
use egui::Pos2;
use crate::catalog::graph::Graph;
use crate::ui::kit::treemap;

/// A package whose last build failed on some machine.
struct Broken {
    item: usize,
    /// Its last finished build on each kind of machine, `Digest::archs` in
    /// order: when it ended and whether it worked. None: never built there.
    on: Vec<Option<(i64, bool)>>,
    /// The latest of its failures.
    at: i64,
}

/// What the overview says, worked out once per catalog.
pub(super) struct Digest {
    hash: String,
    archs: Vec<String>,
    building: Vec<usize>,
    /// (day, built, failed), oldest first.
    days: Vec<(i64, usize, usize)>,
    broken: Vec<Broken>,
    /// The chain of builds each waiting on the one before that takes longest.
    chain: Vec<(usize, i64)>,
    /// Every timed build, one after another.
    all_secs: i64,
    timed: usize,
    /// Machine time by paradigm, most first, and in each its software.
    spent: Vec<(Kind, i64, Vec<(usize, i64)>)>,
}

fn arch_name(a: &str) -> &str {
    match a {
        "x86_64" => "x86-64",
        "aarch64" => "arm64",
        "cuda" => "CUDA",
        a => a,
    }
}

impl Digest {
    fn new(cat: &Catalog) -> Digest {
        let mut archs: Vec<String> = Vec::new();
        for b in 0..cat.boxes.len() {
            let a = cat.box_arch(b);
            if !a.is_empty() && !archs.contains(&a) {
                archs.push(a);
            }
        }
        archs.sort_by_key(|a| (["x86_64", "aarch64", "cuda"].iter().position(|x| x == a).unwrap_or(9), a.clone()));
        let mut broken = Vec::new();
        let mut building = Vec::new();
        for i in 0..cat.items.len() {
            let mut on = vec![None; archs.len()];
            for &k in &cat.by_item[i] {
                let k = k as usize;
                match cat.st_s[k] {
                    b'r' if building.last() != Some(&i) => building.push(i),
                    s @ (b'd' | b'f') => {
                        let end = cat.t0 + cat.st_t[k] + cat.st_d[k];
                        let a = cat.box_arch(cat.box_of_step(k));
                        if let Some(c) = archs.iter().position(|x| *x == a) {
                            if on[c].is_none_or(|(t, _)| t <= end) {
                                on[c] = Some((end, s == b'd'));
                            }
                        }
                    }
                    _ => {}
                }
            }
            if let Some(at) = on.iter().flatten().filter(|x| !x.1).map(|x| x.0).max() {
                broken.push(Broken { item: i, on, at });
            }
        }
        broken.sort_by_key(|b| std::cmp::Reverse(b.at));
        let g = Graph::new(cat.items.iter().map(|it| it.dep.clone()).collect());
        let secs: Vec<i64> = (0..cat.items.len()).map(|i| cat.med(i).unwrap_or(0)).collect();
        // Untimed links add nothing to the wait, so they are not shown in it.
        let chain = g.longest(&secs).into_iter().map(|i| (i as usize, secs[i as usize])).filter(|c| c.1 > 0).collect();
        let mut spent: Vec<(Kind, i64, Vec<(usize, i64)>)> = Vec::new();
        for (i, it) in cat.items.iter().enumerate() {
            let Some(t) = it.st.as_ref().map(|s| s.tot).filter(|t| *t > 0) else { continue };
            match spent.iter_mut().find(|s| s.0 == cat.kind[i]) {
                Some(s) => {
                    s.1 += t;
                    s.2.push((i, t));
                }
                None => spent.push((cat.kind[i], t, vec![(i, t)])),
            }
        }
        spent.sort_by_key(|s| std::cmp::Reverse(s.1));
        spent.iter_mut().for_each(|s| s.2.sort_by_key(|x| std::cmp::Reverse(x.1)));
        let first = cat.st_t.iter().min().map_or(0, |t| t + cat.t0);
        let span = ((cat.generated.max(first) - first) / 86_400 + 2).clamp(14, 400) as usize;
        let mut days = cat.daily(span);
        // On to today: days nothing was built are news too.
        while let Some(&(t, ..)) = days.last().filter(|d| d.0 + 86_400 <= now_secs() && days.len() < 800) {
            days.push((t + 86_400, 0, 0));
        }
        let lead = days.iter().take_while(|d| d.1 + d.2 == 0).count();
        days.drain(..lead.min(days.len().saturating_sub(14)));
        Digest { hash: cat.hash.clone(), archs, building, days, broken, chain, all_secs: secs.iter().sum(), timed: secs.iter().filter(|s| **s > 0).count(), spent }
    }
}

fn heading(ui: &mut egui::Ui, title: &str, said: &str) {
    ui.add_space(14.0);
    ui.label(RichText::new(title).font(theme::display(16.0)).color(theme::text_strong()));
    if !said.is_empty() {
        ui.add(egui::Label::new(RichText::new(said).size(13.0).color(theme::text())).wrap());
    }
    ui.add_space(6.0);
}

/// A tick or a cross, drawn: told apart by shape, whatever the colours.
fn mark(p: &egui::Painter, c: Pos2, ok: bool) {
    if ok {
        let s = Stroke::new(1.6, theme::text());
        p.line_segment([c + egui::vec2(-4.0, 0.5), c + egui::vec2(-1.0, 3.5)], s);
        p.line_segment([c + egui::vec2(-1.0, 3.5), c + egui::vec2(4.5, -3.5)], s);
    } else {
        p.circle_filled(c, 8.0, theme::text_strong());
        let s = Stroke::new(2.0, theme::bg());
        p.line_segment([c + egui::vec2(-3.0, -3.0), c + egui::vec2(3.0, 3.0)], s);
        p.line_segment([c + egui::vec2(-3.0, 3.0), c + egui::vec2(3.0, -3.0)], s);
    }
}

impl SoftwarePane {
    pub(super) fn overview(&mut self, ui: &mut egui::Ui, cat: &Catalog) {
        if self.digest.as_ref().is_none_or(|d| d.hash != cat.hash) {
            self.digest = Some(Arc::new(Digest::new(cat)));
        }
        let Some(d) = self.digest.clone() else { return };
        let mut pick = None;
        let mut day = None;
        egui::ScrollArea::vertical().id_salt("builds-overview").auto_shrink([false, false]).show(ui, |ui| {
            egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 8)).show(ui, |ui| {
                let w = ui.available_width();
                ui.set_max_width(w);
                self.numbers(ui, &d);
                if w > 860.0 {
                    let half = (w - 28.0) / 2.0;
                    ui.horizontal_top(|ui| {
                        ui.spacing_mut().item_spacing.x = 28.0;
                        ui.vertical(|ui| {
                            ui.set_width(half);
                            attention(ui, cat, &d, &mut pick);
                        });
                        ui.vertical(|ui| {
                            ui.set_width(half);
                            by_day(ui, &d, &mut day);
                            waits(ui, cat, &d, &mut pick);
                        });
                    });
                } else {
                    attention(ui, cat, &d, &mut pick);
                    by_day(ui, &d, &mut day);
                    waits(ui, cat, &d, &mut pick);
                }
                spent(ui, cat, &d, &mut pick);
                ui.add_space(16.0);
            });
        });
        if let Some(i) = pick {
            self.open(i);
        }
        if let Some(t) = day {
            // That day on the curves, across the calendar.
            self.calendar = true;
            self.cwin = Some(((t - cat.t0) as f64, (t - cat.t0 + 86_400) as f64));
            self.cywin = None;
            self.view = View::Curves;
        }
    }

    fn numbers(&mut self, ui: &mut egui::Ui, d: &Digest) {
        let week = d.days.iter().rev().take(7).fold((0, 0), |a, x| (a.0 + x.1, a.1 + x.2));
        let idle = d.days.iter().rev().take_while(|x| x.1 + x.2 == 0).count();
        let lately = match (week.0 + week.1, idle) {
            (0, n) if n < d.days.len() => format!("built in the last 7 days; the last was {n} days ago"),
            _ => format!("built in the last 7 days, {} failed", thousands(week.1)),
        };
        let total: i64 = d.spent.iter().map(|s| s.1).sum();
        let chain: i64 = d.chain.iter().map(|c| c.1).sum();
        let shown = [
            (thousands(d.building.len()), "compiling now".to_owned()),
            (thousands(week.0), lately),
            (thousands(d.broken.len()), "with a failed last build".to_owned()),
            (fmt_dur(chain), "the least a full rebuild can take".to_owned()),
            (format!("{} h", thousands((total / 3600) as usize)), "of machine time so far".to_owned()),
        ];
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = egui::vec2(26.0, 8.0);
            for (v, what) in shown {
                let a = ui.painter().layout_no_wrap(v, theme::display(24.0), theme::text_strong());
                let b = ui.painter().layout_no_wrap(what, FontId::proportional(13.0), theme::text());
                let (r, _) = ui.allocate_exact_size(egui::vec2(a.size().x.max(b.size().x), a.size().y + b.size().y + 2.0), Sense::hover());
                let y = a.size().y + 2.0;
                ui.painter().galley(r.min, a, theme::text_strong());
                ui.painter().galley(r.min + egui::vec2(0.0, y), b, theme::text());
            }
        });
    }
}

/// Every package whose last build failed somewhere: a row each, a column a
/// kind of machine.
fn attention(ui: &mut egui::Ui, cat: &Catalog, d: &Digest, pick: &mut Option<usize>) {
    if d.broken.is_empty() {
        heading(ui, "Nothing is broken", "The last build of every package worked on every machine that tried it.");
        return;
    }
    heading(ui, "Needs attention", "The last build failed on at least one kind of machine. Open one for its record.");
    let w = ui.available_width();
    let cw = 58.0;
    let when = 74.0;
    let x_of = |r: Rect, c: usize| r.right() - when - cw * (d.archs.len() - c) as f32 + cw / 2.0;
    let (h, _) = ui.allocate_exact_size(egui::vec2(w, 20.0), Sense::hover());
    for (c, a) in d.archs.iter().enumerate() {
        ui.painter().text(Pos2::new(x_of(h, c), h.center().y), Align2::CENTER_CENTER, arch_name(a), FontId::proportional(12.0), theme::text());
    }
    ui.painter().text(h.right_center() - egui::vec2(4.0, 0.0), Align2::RIGHT_CENTER, "failed", FontId::proportional(12.0), theme::text());
    ui.spacing_mut().item_spacing.y = 2.0;
    for b in d.broken.iter().take(24) {
        let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 26.0), Sense::click());
        let p = ui.painter();
        p.rect_filled(r, 4, if resp.hovered() { theme::surface_hi() } else { theme::surface() });
        p.rect_filled(r.with_max_x(r.left() + 3.0), 1, cat.kind[b.item].color());
        let it = &cat.items[b.item];
        let mut job = egui::text::LayoutJob::default();
        job.append(&it.n, 0.0, egui::TextFormat::simple(FontId::proportional(13.5), theme::text_strong()));
        job.append(cat.kind[b.item].label(), 8.0, egui::TextFormat::simple(FontId::proportional(12.0), theme::text()));
        job.wrap = egui::text::TextWrapping::truncate_at_width((x_of(r, 0) - cw / 2.0 - r.left() - 14.0).max(40.0));
        let g = p.layout_job(job);
        p.galley(Pos2::new(r.left() + 10.0, r.center().y - g.size().y / 2.0), g, theme::text());
        for (c, on) in b.on.iter().enumerate() {
            let at = Pos2::new(x_of(r, c), r.center().y);
            match on {
                Some((_, ok)) => mark(p, at, *ok),
                None => {
                    p.text(at, Align2::CENTER_CENTER, "–", FontId::proportional(12.0), theme::text());
                }
            }
        }
        p.text(r.right_center() - egui::vec2(6.0, 0.0), Align2::RIGHT_CENTER, fmt_ago(now_secs(), b.at), FontId::proportional(12.0), theme::text());
        let said: Vec<String> = d
            .archs
            .iter()
            .zip(&b.on)
            .map(|(a, on)| match on {
                Some((t, true)) => format!("{}: worked {}", arch_name(a), fmt_date(*t)),
                Some((t, false)) => format!("{}: failed {}", arch_name(a), fmt_date(*t)),
                None => format!("{}: not built there", arch_name(a)),
            })
            .collect();
        if resp.on_hover_text(said.join("\n")).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *pick = Some(b.item);
        }
    }
    if d.broken.len() > 24 {
        ui.label(RichText::new(format!("and {} more: search is:failed in Packages", d.broken.len() - 24)).size(12.5).color(theme::text()));
    }
}

/// A bar a day: what was built stands up from the line, what failed hangs
/// under it.
fn by_day(ui: &mut egui::Ui, d: &Digest, day: &mut Option<i64>) {
    heading(ui, "Built each day", "Up: built. Down: failed. Open a day to see its curves.");
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(ui.available_width(), 132.0), Sense::click());
    let p = ui.painter_at(rect);
    let plot = Rect::from_min_max(rect.min + egui::vec2(0.0, 14.0), rect.max - egui::vec2(0.0, 16.0));
    // By square root, or one day of 5,000 flattens every other.
    let (up, down) = d.days.iter().fold((1.0f32, 1.0f32), |a, x| (a.0.max((x.1 as f32).sqrt()), a.1.max((x.2 as f32).sqrt())));
    let line = plot.top() + plot.height() * (up / (up + down)).clamp(0.55, 0.85);
    let (uh, dh) = (line - plot.top(), plot.bottom() - line);
    let bw = plot.width() / d.days.len().max(1) as f32;
    let over = resp.hover_pos().map(|q| (((q.x - plot.left()) / bw) as usize).min(d.days.len().saturating_sub(1)));
    let mut said = f32::NEG_INFINITY;
    for (k, &(t, ok, bad)) in d.days.iter().enumerate() {
        let x = plot.left() + k as f32 * bw;
        let col = Rect::from_min_max(Pos2::new(x + bw * 0.1, plot.top()), Pos2::new(x + bw * 0.9, plot.bottom()));
        if over == Some(k) {
            p.rect_filled(col.expand2(egui::vec2(bw * 0.1, 0.0)), 0, theme::surface_hi());
        }
        if ok > 0 {
            p.rect_filled(col.with_min_y(line - uh * (ok as f32).sqrt() / up).with_max_y(line - 1.0), 1, theme::primary());
        }
        if bad > 0 {
            p.rect_filled(col.with_min_y(line + 1.0).with_max_y(line + dh * (bad as f32).sqrt() / down), 1, theme::text_strong());
        }
        if x > said + 92.0 && x + 74.0 < plot.right() {
            p.text(Pos2::new(x, rect.bottom()), Align2::LEFT_BOTTOM, fmt_day(t), FontId::proportional(12.0), theme::text());
            said = x;
        }
    }
    p.hline(plot.x_range(), line, Stroke::new(1.0, theme::text()));
    if let Some((k, _)) = d.days.iter().enumerate().max_by_key(|x| x.1 .1) {
        let x = (plot.left() + (k as f32 + 0.5) * bw).clamp(plot.left() + 20.0, plot.right() - 20.0);
        p.text(Pos2::new(x, rect.top()), Align2::CENTER_TOP, thousands(d.days[k].1), FontId::proportional(12.0), theme::text_strong());
    }
    if let Some(&(t, ok, bad)) = over.and_then(|k| d.days.get(k)) {
        if resp.on_hover_text_at_pointer(format!("{}\n{} built, {} failed", fmt_day(t), thousands(ok), thousands(bad))).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *day = Some(t);
        }
    }
}

/// The longest chain as steps, each starting when the one before it ends.
fn waits(ui: &mut egui::Ui, cat: &Catalog, d: &Digest, pick: &mut Option<usize>) {
    let sum: i64 = d.chain.iter().map(|c| c.1).sum();
    if sum == 0 {
        return;
    }
    heading(
        ui,
        "What a full rebuild waits for",
        &format!(
            "These {} build one after another, each needing the one before: {} however many machines there are. All {} timed packages in a row take {}.",
            d.chain.len(),
            fmt_dur(sum),
            thousands(d.timed),
            fmt_dur(d.all_secs)
        ),
    );
    let w = ui.available_width();
    let name = (w * 0.32).clamp(96.0, 190.0);
    let mut at = 0;
    ui.spacing_mut().item_spacing.y = 1.0;
    for &(i, s) in &d.chain {
        let (r, resp) = ui.allocate_exact_size(egui::vec2(w, 20.0), Sense::click());
        let p = ui.painter();
        if resp.hovered() {
            p.rect_filled(r, 3, theme::surface_hi());
        }
        let mut job = egui::text::LayoutJob::simple_singleline(cat.items[i].n.clone(), FontId::proportional(12.5), theme::text_strong());
        job.wrap = egui::text::TextWrapping::truncate_at_width(name - 8.0);
        let g = p.layout_job(job);
        p.galley(Pos2::new(r.left() + 2.0, r.center().y - g.size().y / 2.0), g, theme::text_strong());
        let track = Rect::from_min_max(Pos2::new(r.left() + name, r.top() + 4.0), Pos2::new(r.right() - 58.0, r.bottom() - 4.0));
        let x = |t: i64| track.left() + track.width() * t as f32 / sum as f32;
        p.hline(track.x_range(), track.bottom(), Stroke::new(1.0, theme::pane_brd()));
        let bar = Rect::from_min_max(Pos2::new(x(at), track.top()), Pos2::new(x(at + s).max(x(at) + 2.0), track.bottom()));
        p.rect_filled(bar, 1, cat.kind[i].color());
        p.text(Pos2::new(bar.right() + 5.0, r.center().y), Align2::LEFT_CENTER, fmt_dur(s), FontId::proportional(12.0), theme::text());
        at += s;
        if resp.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *pick = Some(i);
        }
    }
}

/// Machine time as area: a block a paradigm, a tile a package.
fn spent(ui: &mut egui::Ui, cat: &Catalog, d: &Digest, pick: &mut Option<usize>) {
    if d.spent.is_empty() {
        return;
    }
    heading(ui, "Where the machine time goes", "Every build so far, failures included: the larger the tile, the longer the machines spent on it.");
    let w = ui.available_width();
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(w, (w * 0.42).clamp(260.0, 460.0)), Sense::click());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let p = ui.painter_at(rect);
    let ws: Vec<f32> = d.spent.iter().map(|s| s.1 as f32).collect();
    let q = resp.hover_pos();
    let mut hit = None;
    for ((kind, sum, items), r) in d.spent.iter().zip(treemap::layout(&ws, rect)) {
        let r = r.shrink(1.5);
        let roomy = r.width() > 70.0 && r.height() > 50.0;
        let inner = if roomy { r.with_min_y(r.top() + 20.0) } else { r };
        if roomy {
            p.with_clip_rect(r).text(r.left_top() + egui::vec2(2.0, 10.0), Align2::LEFT_CENTER, format!("{}  {} h", kind.label(), thousands((*sum / 3600) as usize)), theme::display(13.0), theme::text_strong());
        }
        let c = kind.color();
        let ink = if 0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32 > 130.0 { Color32::from_rgb(0x10, 0x14, 0x1a) } else { Color32::WHITE };
        let ws: Vec<f32> = items.iter().map(|x| x.1 as f32).collect();
        for (&(i, t), r) in items.iter().zip(treemap::layout(&ws, inner)) {
            p.rect_filled(r.shrink(if r.width().min(r.height()) > 5.0 { 0.75 } else { 0.2 }), 0, c);
            if q.is_some_and(|q| r.contains(q)) {
                hit = Some((i, t, r));
            }
            if r.width() >= 30.0 {
                treemap::label(&p, r, &cat.items[i].n, Some(&fmt_dur(t)), ink);
            }
        }
    }
    if let Some((i, t, r)) = hit {
        p.rect_stroke(r, 0, Stroke::new(2.0, theme::text_strong()), egui::StrokeKind::Inside);
        let st = cat.items[i].st.clone().unwrap_or_default();
        let mut said = format!("{}\n{} over {} builds, {} failed", cat.items[i].n, fmt_dur(t), thousands(st.n as usize), thousands(st.fail as usize));
        if let Some(m) = st.med {
            said.push_str(&format!("\nusually {}", fmt_dur(m)));
        }
        if resp.on_hover_text_at_pointer(said).on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
            *pick = Some(i);
        }
    }
}

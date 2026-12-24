//! Areas in proportion to numbers, filling a rectangle with tiles as near to
//! square as they go (Bruls, Huizing and van Wijk's squarified treemap): the
//! Atlas's map, and where Builds' hours went.

use eframe::egui::{self, pos2, Rect};

/// A tile per weight, in the order given. Give them largest first: the big
/// ones then stand together at the top left and the rest follow. A weight of
/// zero or less gets an empty tile.
pub fn layout(weights: &[f32], within: Rect) -> Vec<Rect> {
    let mut out = vec![Rect::from_min_size(within.min, eframe::egui::Vec2::ZERO); weights.len()];
    let total: f64 = weights.iter().map(|w| w.max(0.0) as f64).sum();
    if total <= 0.0 || within.width() <= 0.0 || within.height() <= 0.0 {
        return out;
    }
    let scale = within.width() as f64 * within.height() as f64 / total;
    let (mut x, mut y, mut w, mut h) = (within.left() as f64, within.top() as f64, within.width() as f64, within.height() as f64);
    let mut i = 0;
    while i < weights.len() {
        // One row along the shorter side, taking tiles while they get squarer.
        let side = w.min(h).max(1e-6);
        let (mut sum, mut lo, mut hi, mut worst, mut j) = (0.0f64, f64::MAX, 0.0f64, f64::MAX, i);
        while j < weights.len() {
            let a = weights[j].max(0.0) as f64 * scale;
            if a <= 0.0 {
                j += 1;
                continue;
            }
            let (s, l, g) = (sum + a, lo.min(a), hi.max(a));
            let now = (side * side * g / (s * s)).max(s * s / (side * side * l));
            if now > worst {
                break;
            }
            (sum, lo, hi, worst) = (s, l, g, now);
            j += 1;
        }
        let deep = sum / side;
        let mut along = 0.0;
        for k in i..j {
            let a = weights[k].max(0.0) as f64 * scale;
            if a <= 0.0 {
                continue;
            }
            let len = a / deep.max(1e-9);
            let (x0, y0, x1, y1) = if w >= h { (x, y + along, x + deep, y + along + len) } else { (x + along, y, x + along + len, y + deep) };
            out[k] = Rect::from_min_max(pos2(x0 as f32, y0 as f32), pos2(x1 as f32, y1 as f32));
            along += len;
        }
        if w >= h {
            x += deep;
            w = (w - deep).max(0.0);
        } else {
            y += deep;
            h = (h - deep).max(0.0);
        }
        i = j.max(i + 1);
    }
    out
}

/// A tile's name as large as fits, shortened when even the smallest readable
/// size does not, with a second line under it where there is height for one.
/// Nothing at all on a tile too small to be read.
pub(crate) fn label(p: &egui::Painter, r: Rect, name: &str, under: Option<&str>, ink: egui::Color32) {
    const LEAST: f32 = 9.5;
    let w = r.width() - 6.0;
    if w < 24.0 || r.height() < LEAST + 3.0 {
        return;
    }
    let most = (r.height() * 0.6).clamp(LEAST, 18.0);
    let mut g = p.layout_no_wrap(name.to_owned(), egui::FontId::proportional(most), ink);
    if g.size().x > w {
        let size = (most * w / g.size().x * 2.0).floor() / 2.0;
        let mut job = egui::text::LayoutJob::simple_singleline(name.to_owned(), egui::FontId::proportional(size.max(LEAST)), ink);
        job.wrap = egui::text::TextWrapping::truncate_at_width(w + 1.0);
        g = p.layout_job(job);
    }
    let sub = under.map(|t| p.layout_no_wrap(t.to_owned(), egui::FontId::proportional((g.size().y * 0.62).clamp(LEAST, 13.0)), ink)).filter(|s| s.size().x <= w && s.size().y + g.size().y + 2.0 <= r.height());
    let h = g.size().y + sub.as_ref().map_or(0.0, |s| s.size().y);
    let top = r.center().y - h / 2.0;
    let gh = g.size().y;
    p.galley(egui::pos2(r.center().x - g.size().x / 2.0, top), g, ink);
    if let Some(s) = sub {
        p.galley(egui::pos2(r.center().x - s.size().x / 2.0, top + gh), s, ink);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_fill_the_rectangle_in_proportion_and_stay_inside() {
        let within = Rect::from_min_max(pos2(10.0, 20.0), pos2(410.0, 220.0));
        let ws: Vec<f32> = (1..=200).rev().map(|k| k as f32).chain([0.0]).collect();
        let r = layout(&ws, within);
        let total: f32 = ws.iter().sum();
        for (t, w) in r.iter().zip(&ws) {
            assert!((t.area() - 80_000.0 * w / total).abs() < 1.0, "{w}: {}", t.area());
            assert!(*w == 0.0 || within.expand(0.1).contains_rect(*t), "{t:?}");
        }
        for a in 0..20 {
            for b in 0..a {
                let o = r[a].intersect(r[b]);
                assert!(o.width() < 0.01 || o.height() < 0.01, "{a} over {b}");
            }
        }
    }

    #[test]
    fn nothing_to_show_is_no_tiles_not_a_crash() {
        assert!(layout(&[], Rect::ZERO).is_empty());
        assert_eq!(layout(&[0.0, 0.0], Rect::from_min_size(pos2(0.0, 0.0), eframe::egui::vec2(9.0, 9.0))).len(), 2);
    }
}

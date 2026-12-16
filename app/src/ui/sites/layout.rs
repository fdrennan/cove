//! The Sites wall's windows, arranged the way Cove's tabs are (operator,
//! 2026-12-15: "sites window management should be more like what the tabs
//! window management is in cove, more easily draggable and settable"): up
//! to four columns of up to four windows, each window one or more sites as
//! tabs. A site dragged onto a window joins it; onto a window's edge it
//! opens a column or a window there; the borders between windows drag. The
//! same rules as ui/ide/dock.rs, whose `Drop` and `At` it speaks, over
//! sites (hostnames) instead of tabs.
//!
//! The open tabs decide what is on the wall: `sync` adds a newly opened site
//! (a window of its own while there is room, else beside the selected one)
//! and drops a closed one. Pure data; sites.rs draws it.

use eframe::egui::{self, Pos2, Rect};
use serde::{Deserialize, Serialize};

use crate::ui::ide::dock::{At, Drop, MAX};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Win {
    pub sites: Vec<String>,
    pub front: Option<String>,
}

impl Win {
    fn of(h: &str) -> Win {
        Win { sites: vec![h.to_owned()], front: Some(h.to_owned()) }
    }

    /// The site shown: the front one, else the first.
    pub fn shown(&self) -> Option<&str> {
        self.front.as_deref().filter(|f| self.sites.iter().any(|s| s == f)).or(self.sites.first().map(String::as_str))
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Layout {
    pub cols: Vec<Vec<Win>>,
    /// Each column's share of the width, each window's of its column's
    /// height; each list sums to 1.
    pub widths: Vec<f32>,
    pub heights: Vec<Vec<f32>>,
}

/// How a preset lays the sites out.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Arrange {
    /// The selected site large on the left, the others stacked on the right.
    Focus,
    /// Every site its own window, as even as the count allows.
    Grid,
    /// Every site a tab of one window.
    Tabs,
}

impl Layout {
    pub fn find(&self, h: &str) -> Option<At> {
        self.cols.iter().enumerate().find_map(|(c, col)| col.iter().position(|w| w.sites.iter().any(|s| s == h)).map(|r| (c, r)))
    }

    pub fn win(&self, (c, r): At) -> Option<&Win> {
        self.cols.get(c)?.get(r)
    }

    fn win_mut(&mut self, (c, r): At) -> Option<&mut Win> {
        self.cols.get_mut(c)?.get_mut(r)
    }

    fn count(&self) -> usize {
        self.cols.iter().map(Vec::len).sum()
    }

    /// `h` in front of its window.
    pub fn bring(&mut self, h: &str) {
        if let Some(at) = self.find(h) {
            self.win_mut(at).expect("found").front = Some(h.to_owned());
        }
    }

    /// The layout after `h` is dropped at `d`: its window loses it (closing
    /// if that was its last site), the target gains it, in front.
    pub fn dropped(&self, h: &str, d: Drop) -> Layout {
        let mut g = self.clone();
        let Some(src) = g.find(h) else { return g };
        if d == Drop::Join(src.0, src.1) {
            g.cols[src.0][src.1].front = Some(h.to_owned());
            return g;
        }
        let w = &mut g.cols[src.0][src.1];
        w.sites.retain(|s| s != h);
        if w.front.as_deref() == Some(h) {
            w.front = w.sites.first().cloned();
        }
        match d {
            Drop::Join(c, r) => {
                if let Some(w) = g.win_mut((c, r)) {
                    w.sites.push(h.to_owned());
                    w.front = Some(h.to_owned());
                }
            }
            Drop::Col(at) => {
                let at = at.min(g.cols.len());
                g.cols.insert(at, vec![Win::of(h)]);
                g.widths.insert(at.min(g.widths.len()), 0.0);
                g.heights.insert(at.min(g.heights.len()), vec![1.0]);
            }
            Drop::Row(c, at) => {
                if let Some(col) = g.cols.get_mut(c) {
                    let at = at.min(col.len());
                    col.insert(at, Win::of(h));
                    if let Some(hs) = g.heights.get_mut(c) {
                        hs.insert(at.min(hs.len()), 0.0);
                    }
                }
            }
        }
        g.prune();
        g.fix_sizes();
        g
    }

    /// Whether `d` keeps the layout within MAX × MAX.
    pub fn fits(&self, h: &str, d: Drop) -> bool {
        let g = self.dropped(h, d);
        g.cols.len() <= MAX && g.cols.iter().all(|c| c.len() <= MAX)
    }

    fn prune(&mut self) {
        self.widths.resize(self.cols.len(), 0.0);
        self.heights.resize(self.cols.len(), Vec::new());
        for c in (0..self.cols.len()).rev() {
            self.heights[c].resize(self.cols[c].len(), 0.0);
            for r in (0..self.cols[c].len()).rev() {
                if self.cols[c][r].sites.is_empty() {
                    self.cols[c].remove(r);
                    self.heights[c].remove(r);
                }
            }
            if self.cols[c].is_empty() {
                self.cols.remove(c);
                self.widths.remove(c);
                self.heights.remove(c);
            }
        }
    }

    /// Every list as long as what it sizes, summing to 1; a new place (a
    /// zero share) makes its list even.
    fn fix_sizes(&mut self) {
        fn fix(v: &mut Vec<f32>, n: usize) {
            v.resize(n, 0.0);
            if n == 0 {
                return;
            }
            if v.iter().any(|x| !x.is_finite() || *x <= 0.01) {
                *v = vec![1.0 / n as f32; n];
                return;
            }
            let sum: f32 = v.iter().sum();
            v.iter_mut().for_each(|x| *x /= sum);
        }
        fix(&mut self.widths, self.cols.len());
        self.heights.resize(self.cols.len(), Vec::new());
        for (c, col) in self.cols.iter().enumerate() {
            fix(&mut self.heights[c], col.len());
        }
    }

    /// The wall follows the open tabs: a closed site leaves, an opened one
    /// comes in - a window of its own while there is room (a new column up
    /// to MAX, then a window under the last column's), else a tab beside the
    /// selected site. An empty layout starts as Focus.
    pub fn sync(&mut self, open: &[String], active: Option<&str>) {
        for col in &mut self.cols {
            for w in col.iter_mut() {
                w.sites.retain(|s| open.contains(s));
                let mut seen = Vec::new();
                w.sites.retain(|s| {
                    let new = !seen.contains(s);
                    seen.push(s.clone());
                    new
                });
            }
        }
        // A site in two windows (a hand-edited store) keeps its first.
        let mut seen: Vec<String> = Vec::new();
        for col in &mut self.cols {
            for w in col.iter_mut() {
                w.sites.retain(|s| {
                    let new = !seen.contains(s);
                    seen.push(s.clone());
                    new
                });
            }
        }
        self.prune();
        if self.cols.is_empty() {
            *self = Layout::arranged(open, active, Arrange::Focus);
            return;
        }
        for h in open {
            if self.find(h).is_some() {
                continue;
            }
            let d = if self.cols.len() < MAX {
                Drop::Col(self.cols.len())
            } else if self.cols.last().is_some_and(|c| c.len() < MAX) {
                Drop::Row(self.cols.len() - 1, usize::MAX)
            } else {
                let at = active.and_then(|a| self.find(a)).unwrap_or((0, 0));
                Drop::Join(at.0, at.1)
            };
            self.place(h, d);
        }
        for col in &mut self.cols {
            for w in col.iter_mut() {
                w.front = w.shown().map(str::to_owned);
            }
        }
        self.fix_sizes();
    }

    /// `h`, in no window yet, put at `d`.
    fn place(&mut self, h: &str, d: Drop) {
        match d {
            Drop::Join(c, r) => {
                if let Some(w) = self.win_mut((c, r)) {
                    w.sites.push(h.to_owned());
                }
            }
            Drop::Col(at) => {
                let at = at.min(self.cols.len());
                self.cols.insert(at, vec![Win::of(h)]);
                self.widths.insert(at.min(self.widths.len()), 0.0);
                self.heights.insert(at.min(self.heights.len()), vec![1.0]);
            }
            Drop::Row(c, at) => {
                if let Some(col) = self.cols.get_mut(c) {
                    let at = at.min(col.len());
                    col.insert(at, Win::of(h));
                    if let Some(hs) = self.heights.get_mut(c) {
                        hs.insert(at.min(hs.len()), 0.0);
                    }
                }
            }
        }
        self.fix_sizes();
    }

    /// The open sites laid out by a preset.
    pub fn arranged(open: &[String], active: Option<&str>, how: Arrange) -> Layout {
        let mut order: Vec<&String> = open.iter().collect();
        if let Some(a) = active {
            order.sort_by_key(|h| h.as_str() != a);
        }
        let mut g = Layout::default();
        if order.is_empty() {
            return g;
        }
        let win = |hs: &[&String]| Win { sites: hs.iter().map(|h| (*h).clone()).collect(), front: hs.first().map(|h| (*h).clone()) };
        match how {
            Arrange::Tabs => {
                g.cols = vec![vec![win(&order)]];
            }
            Arrange::Focus if order.len() > 1 => {
                // The rest stacked on the right, at most MAX high; extras join the last.
                let rest = &order[1..];
                let mut right: Vec<Win> = rest.iter().take(MAX).map(|h| Win::of(h)).collect();
                if rest.len() > MAX {
                    let last = right.last_mut().unwrap();
                    last.sites.extend(rest[MAX..].iter().map(|h| (*h).clone()));
                }
                g.cols = vec![vec![win(&order[..1])], right];
                g.widths = vec![0.62, 0.38];
            }
            Arrange::Focus => g.cols = vec![vec![win(&order)]],
            Arrange::Grid => {
                let n = order.len().min(MAX * MAX);
                let cols = ((n as f32).sqrt().ceil() as usize).clamp(1, MAX);
                let rows = n.div_ceil(cols);
                for c in 0..cols {
                    let col: Vec<Win> = order.iter().skip(c * rows).take(rows).map(|h| Win::of(h)).collect();
                    if !col.is_empty() {
                        g.cols.push(col);
                    }
                }
                if order.len() > n {
                    let last = g.cols.last_mut().unwrap().last_mut().unwrap();
                    last.sites.extend(order[n..].iter().map(|h| (*h).clone()));
                }
            }
        }
        g.fix_sizes();
        g
    }

    /// Every window, left to right, top to bottom.
    pub fn windows(&self) -> Vec<At> {
        self.cols.iter().enumerate().flat_map(|(c, col)| (0..col.len()).map(move |r| (c, r))).collect()
    }

    /// Where each window sits in `area`, `gap` apart, and each splitter:
    /// (gap, between columns, column, the boundary's index).
    pub fn rects(&self, area: Rect, gap: f32) -> (Vec<(At, Rect)>, Vec<(Rect, bool, usize, usize)>) {
        let n = self.cols.len();
        let usable_w = (area.width() - gap * n.saturating_sub(1) as f32).max(1.0);
        let (mut out, mut gaps) = (Vec::new(), Vec::new());
        let mut x = area.left();
        for (c, col) in self.cols.iter().enumerate() {
            let w = usable_w * self.widths.get(c).copied().unwrap_or(1.0 / n as f32);
            let usable_h = (area.height() - gap * col.len().saturating_sub(1) as f32).max(1.0);
            let mut y = area.top();
            for r in 0..col.len() {
                let h = usable_h * self.heights.get(c).and_then(|h| h.get(r)).copied().unwrap_or(1.0 / col.len() as f32);
                out.push(((c, r), Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, h))));
                y += h;
                if r + 1 < col.len() {
                    gaps.push((Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, gap)), false, c, r));
                    y += gap;
                }
            }
            x += w;
            if c + 1 < n {
                gaps.push((Rect::from_min_size(egui::pos2(x, area.top()), egui::vec2(gap, area.height())), true, c, c));
                x += gap;
            }
        }
        (out, gaps)
    }

    /// Move the splitter after column `i` (upright) or after window `i` of
    /// column `c` to `p`: only its two neighbours change, neither under a
    /// usable size.
    pub fn split_to(&mut self, area: Rect, gap: f32, upright: bool, c: usize, i: usize, p: Pos2) {
        let (shares, total, start, at, min) = if upright {
            let n = self.cols.len();
            let total = area.width() - gap * n.saturating_sub(1) as f32;
            let before: f32 = self.widths[..i.min(n)].iter().sum::<f32>() * total + gap * i as f32;
            (&mut self.widths, total, area.left() + before, p.x, 240.0)
        } else {
            let Some(hs) = self.heights.get_mut(c) else { return };
            let n = hs.len();
            let total = area.height() - gap * n.saturating_sub(1) as f32;
            let before: f32 = hs[..i.min(n)].iter().sum::<f32>() * total + gap * i as f32;
            (hs, total, area.top() + before, p.y, 140.0)
        };
        if total <= 0.0 || i + 1 >= shares.len() {
            return;
        }
        let pair = shares[i] + shares[i + 1];
        let lo = (min / total).min(pair / 2.0);
        let first = ((at - gap / 2.0 - start) / total).clamp(lo, pair - lo);
        shares[i] = first;
        shares[i + 1] = pair - first;
    }

    /// A splitter double-clicked: that list shares evenly again.
    pub fn split_even(&mut self, upright: bool, c: usize) {
        let Some(v) = (if upright { Some(&mut self.widths) } else { self.heights.get_mut(c) }) else { return };
        let n = v.len().max(1);
        *v = vec![1.0 / n as f32; n];
    }

    /// Where `h` let go at `p` goes: a window's strip or middle joins it;
    /// near an edge, a new column or window there, as the tabs do
    /// (app.rs drop_target). Beyond MAX × MAX an edge joins instead.
    pub fn drop_at(&self, h: &str, rects: &[(At, Rect)], strips: &[(At, Rect)], p: Pos2) -> Option<Drop> {
        if let Some(&(at, _)) = strips.iter().find(|(_, r)| r.contains(p)) {
            return Some(Drop::Join(at.0, at.1));
        }
        let &((c, r), rect) = rects.iter().min_by(|a, b| a.1.distance_to_pos(p).total_cmp(&b.1.distance_to_pos(p)))?;
        let band_x = (rect.width() * 0.22).clamp(36.0, 180.0);
        let band_y = (rect.height() * 0.22).clamp(36.0, 160.0);
        let edges = [
            (p.x - rect.left(), band_x, Drop::Col(c)),
            (rect.right() - p.x, band_x, Drop::Col(c + 1)),
            (p.y - rect.top(), band_y, Drop::Row(c, r)),
            (rect.bottom() - p.y, band_y, Drop::Row(c, r + 1)),
        ];
        let edge = edges.into_iter().filter(|(d, band, _)| *d < *band).min_by(|a, b| (a.0 / a.1).total_cmp(&(b.0 / b.1))).map(|e| e.2);
        Some(match edge {
            Some(d) if self.fits(h, d) => d,
            _ => Drop::Join(c, r),
        })
    }

    /// How many windows there are: for the bar's words.
    pub fn n_windows(&self) -> usize {
        self.count()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hosts(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("s{i}.io")).collect()
    }

    fn sites(g: &Layout) -> Vec<Vec<Vec<String>>> {
        g.cols.iter().map(|c| c.iter().map(|w| w.sites.clone()).collect()).collect()
    }

    #[test]
    fn presets_lay_the_open_sites_out() {
        let open = hosts(3);
        let f = Layout::arranged(&open, Some("s1.io"), Arrange::Focus);
        assert_eq!(sites(&f), vec![vec![vec!["s1.io".to_owned()]], vec![vec!["s0.io".to_owned()], vec!["s2.io".to_owned()]]]);
        assert!((f.widths[0] - 0.62).abs() < 1e-4);
        let g = Layout::arranged(&hosts(5), None, Arrange::Grid);
        assert_eq!(g.cols.len(), 3);
        assert_eq!(g.n_windows(), 5);
        let t = Layout::arranged(&open, None, Arrange::Tabs);
        assert_eq!(t.n_windows(), 1);
        assert_eq!(t.cols[0][0].sites.len(), 3);
        // Twenty sites: 4×4 windows, the rest as tabs of the last.
        let big = Layout::arranged(&hosts(20), None, Arrange::Grid);
        assert_eq!(big.n_windows(), 16);
        assert_eq!(big.cols[3][3].sites.len(), 5);
    }

    #[test]
    fn a_site_dragged_joins_a_window_or_opens_one_at_an_edge() {
        let g = Layout::arranged(&hosts(3), None, Arrange::Focus);
        let j = g.dropped("s2.io", Drop::Join(0, 0));
        assert_eq!(j.find("s2.io"), Some((0, 0)));
        assert_eq!(j.cols[0][0].front.as_deref(), Some("s2.io"));
        assert_eq!(j.n_windows(), 2, "its old window closed");
        let c = g.dropped("s2.io", Drop::Col(0));
        assert_eq!(c.find("s2.io"), Some((0, 0)));
        assert_eq!(c.cols.len(), 3);
        assert!((c.widths.iter().sum::<f32>() - 1.0).abs() < 1e-4);
        // Where a drop lands, from the drawn windows.
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 800.0));
        let (rects, _) = g.rects(area, 10.0);
        let left = rects.iter().find(|(at, _)| *at == (0, 0)).unwrap().1;
        assert_eq!(g.drop_at("s2.io", &rects, &[], left.center()), Some(Drop::Join(0, 0)));
        assert_eq!(g.drop_at("s2.io", &rects, &[], egui::pos2(left.left() + 5.0, left.center().y)), Some(Drop::Col(0)));
        assert_eq!(g.drop_at("s2.io", &rects, &[], egui::pos2(left.center().x, left.bottom() - 5.0)), Some(Drop::Row(0, 1)));
    }

    #[test]
    fn the_wall_follows_the_open_tabs() {
        let mut g = Layout::arranged(&hosts(2), Some("s0.io"), Arrange::Focus);
        g.sync(&hosts(3), Some("s0.io"));
        assert_eq!(g.find("s2.io"), Some((2, 0)), "a new column while there is room");
        g.sync(&["s0.io".to_owned(), "s2.io".to_owned()], None);
        assert!(g.find("s1.io").is_none());
        assert_eq!(g.cols.len(), 2);
        let mut e = Layout::default();
        e.sync(&hosts(2), Some("s1.io"));
        assert_eq!(e.find("s1.io"), Some((0, 0)), "an empty wall starts as Focus");
    }

    #[test]
    fn a_border_drags_and_keeps_both_sides_usable() {
        let mut g = Layout::arranged(&hosts(2), None, Arrange::Grid);
        let area = Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1010.0, 800.0));
        g.split_to(area, 10.0, true, 0, 0, egui::pos2(305.0, 10.0));
        assert!((g.widths[0] - 0.3).abs() < 0.01, "{:?}", g.widths);
        g.split_to(area, 10.0, true, 0, 0, egui::pos2(5.0, 10.0));
        assert!(g.widths[0] * 1000.0 >= 239.0, "never under a usable width: {:?}", g.widths);
        g.split_even(true, 0);
        assert_eq!(g.widths, vec![0.5, 0.5]);
    }
}

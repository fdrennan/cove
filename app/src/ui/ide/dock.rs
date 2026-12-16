//! Cove's windows: up to four columns, each up to four windows, each
//! window a strip of tabs (operator, 2026-11-18: "we want to be able to go
//! 4x4"; it was 3x3 from 2026-10-19: "instead of 2x2 tab
//! locations want to be able to go up to 3x3 where you can stretch windows to
//! those locations, only 3x3 if have two open and move on to middle for
//! example, should be able to get sucked into existing tab location").
//!
//! The four fixed corners it replaces could only open a window where a corner
//! already was. Here the layout is what is open: columns left to right, each
//! a stack of windows top to bottom, so a tab dropped on the middle of a
//! window joins it, and one dropped on a window's edge opens a column or a
//! window beside it - between two columns, or between two windows - up to
//! three of each. A window left without tabs closes, and its neighbours take
//! its room.
//!
//! Pure data here; app.rs draws it and turns a drag into a `Drop`.

use serde::{Deserialize, Serialize};

use crate::ui::ide::Tab;

/// At most this many columns, and windows in a column.
pub const MAX: usize = 4;

/// A window's place: (column, row).
pub type At = (usize, usize);

/// One window: its tabs, and the one in front.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Win {
    pub tabs: Vec<Tab>,
    pub front: Option<Tab>,
}

impl Win {
    fn of(t: Tab) -> Win {
        Win { tabs: vec![t], front: Some(t) }
    }

    /// The tab shown: the front one, else the first.
    pub fn shown(&self) -> Option<Tab> {
        self.front.filter(|t| self.tabs.contains(t)).or_else(|| self.tabs.first().copied())
    }
}

/// Where a dragged tab lands.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Drop {
    /// Into the window at (column, row), in front.
    Join(usize, usize),
    /// A new column at this index (0 = the far left).
    Col(usize),
    /// A new window in column `.0`, at row `.1`.
    Row(usize, usize),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Grid {
    pub cols: Vec<Vec<Win>>,
    /// Each column's share of the width, and each window's of its column's
    /// height; each list sums to 1.
    pub widths: Vec<f32>,
    pub heights: Vec<Vec<f32>>,
    /// The tabs kept in the bottom bar instead of a window, in its order
    /// (operator, 2026-12-15: every name "can all be one or the other",
    /// moved by drag). Each tab is in a window or here, never both; a
    /// layout saved before this had Messages here and nothing else.
    #[serde(default = "default_bar")]
    pub bar: Vec<Tab>,
    /// Columns folded into a rail at the side (operator, 2026-12-16: "when
    /// we hit that limit - i want it to collapse into a sidebar ... and give
    /// the other window of tabs full screen, clicking on the bar ... will
    /// bring it back"). Held by a tab in the column, not its index, so a
    /// column moved by a drop stays folded.
    #[serde(default)]
    pub folded: Vec<Tab>,
}

fn default_bar() -> Vec<Tab> {
    vec![Tab::Messages]
}

impl Default for Grid {
    /// Three columns (operator, 2026-12-09: "this window layout of agents
    /// (files/editor) and App needs to be the default across all domains"):
    /// the agent on the left; Files over the Editor in the middle; and on the
    /// right the site in App, in front of its Logs, Jobs, Environment, Plots,
    /// Viewer, Settings and the Console.
    fn default() -> Self {
        let right = Win {
            tabs: vec![Tab::Logs, Tab::Jobs, Tab::Environment, Tab::Plots, Tab::Viewer, Tab::Account, Tab::Console, Tab::App],
            front: Some(Tab::App),
        };
        Grid {
            // Tree beside Files, behind it (structure.rs, 2026-12-15).
            cols: vec![vec![Win::of(Tab::Agents)], vec![Win { tabs: vec![Tab::Files, Tab::Tree], front: Some(Tab::Files) }, Win::of(Tab::Editor)], vec![right]],
            widths: vec![0.27, 0.31, 0.42],
            heights: vec![vec![1.0], vec![0.45, 0.55], vec![1.0]],
            bar: default_bar(),
            folded: Vec::new(),
        }
    }
}

/// Which default a saved layout was made from: below this, Cove opens on the
/// default above once, and then keeps what the person makes of it.
pub const LAYOUT: u32 = 2;

impl Grid {
    /// The 2×2 corners a layout was saved in before 2026-10-19 (top-left,
    /// top-right, bottom-left, bottom-right) and the left column's share:
    /// read back as the same windows, so nobody's layout is lost.
    pub fn from_corners(cells: &[Vec<Tab>; 4], front: &[Option<Tab>; 4], split_x: Option<f32>) -> Grid {
        let mut cols = Vec::new();
        for col in [[0, 2], [1, 3]] {
            let wins: Vec<Win> = col.iter().filter(|&&c| !cells[c].is_empty()).map(|&c| Win { tabs: cells[c].clone(), front: front[c] }).collect();
            if !wins.is_empty() {
                cols.push(wins);
            }
        }
        let widths = match cols.len() {
            2 => {
                let x = split_x.unwrap_or(0.6).clamp(0.1, 0.9);
                vec![x, 1.0 - x]
            }
            _ => Vec::new(),
        };
        let mut g = Grid { cols, widths, heights: Vec::new(), bar: default_bar(), folded: Vec::new() };
        g.mend();
        g
    }

    pub fn find(&self, t: Tab) -> Option<At> {
        self.cols.iter().enumerate().find_map(|(c, col)| col.iter().position(|w| w.tabs.contains(&t)).map(|r| (c, r)))
    }

    pub fn win(&self, (c, r): At) -> Option<&Win> {
        self.cols.get(c)?.get(r)
    }

    pub fn win_mut(&mut self, (c, r): At) -> Option<&mut Win> {
        self.cols.get_mut(c)?.get_mut(r)
    }

    /// Every window, left to right, top to bottom.
    pub fn windows(&self) -> Vec<At> {
        self.cols.iter().enumerate().flat_map(|(c, col)| (0..col.len()).map(move |r| (c, r))).collect()
    }

    /// `t` in front of its window; `soft` only where a console is in front
    /// (a run swaps Console and Terminal, never covers the agent or a file).
    pub fn bring(&mut self, t: Tab, soft: bool) {
        let Some(at) = self.find(t) else { return };
        let w = self.win_mut(at).expect("found");
        if !soft || matches!(w.shown(), Some(Tab::Console | Tab::Terminal)) {
            w.front = Some(t);
        }
    }

    /// The layout after `t` is dropped at `d`. Its window loses it (and
    /// closes if that was its last tab); the target gains it, in front.
    /// A tab from the bottom bar leaves the bar for the target.
    pub fn dropped(&self, t: Tab, d: Drop) -> Grid {
        let mut g = self.clone();
        match g.find(t) {
            Some(src) => {
                if d == Drop::Join(src.0, src.1) {
                    g.cols[src.0][src.1].front = Some(t);
                    return g;
                }
                let w = &mut g.cols[src.0][src.1];
                w.tabs.retain(|x| *x != t);
                if w.front == Some(t) {
                    w.front = w.tabs.first().copied();
                }
            }
            None if g.bar.contains(&t) => g.bar.retain(|x| *x != t),
            None => return g,
        }
        // New places get a zero share, sized below; indices are the layout's
        // before anything closes, so nothing has moved yet.
        match d {
            Drop::Join(c, r) => {
                if let Some(w) = g.win_mut((c, r)) {
                    w.tabs.push(t);
                    w.front = Some(t);
                }
            }
            Drop::Col(at) => {
                let at = at.min(g.cols.len());
                g.cols.insert(at, vec![Win::of(t)]);
                g.widths.insert(at.min(g.widths.len()), 0.0);
                g.heights.insert(at.min(g.heights.len()), vec![1.0]);
            }
            Drop::Row(c, at) => {
                if let Some(col) = g.cols.get_mut(c) {
                    let at = at.min(col.len());
                    col.insert(at, Win::of(t));
                    if let Some(h) = g.heights.get_mut(c) {
                        h.insert(at.min(h.len()), 0.0);
                    }
                }
            }
        }
        g.prune();
        g.fix_sizes();
        g
    }

    /// The layout with `t` moved to the end of the bottom bar. The last tab
    /// in a window stays: a layout with no windows has nowhere to work.
    pub fn to_bar(&self, t: Tab) -> Grid {
        let mut g = self.clone();
        let docked: usize = g.cols.iter().flatten().map(|w| w.tabs.len()).sum();
        let Some(src) = g.find(t) else { return g };
        if docked <= 1 {
            return g;
        }
        let w = &mut g.cols[src.0][src.1];
        w.tabs.retain(|x| *x != t);
        if w.front == Some(t) {
            w.front = w.tabs.first().copied();
        }
        g.bar.push(t);
        g.prune();
        g.fix_sizes();
        g
    }

    /// Whether `t` may leave its window for the bar (not the last one).
    pub fn can_bar(&self, t: Tab) -> bool {
        self.find(t).is_some() && self.cols.iter().flatten().map(|w| w.tabs.len()).sum::<usize>() > 1
    }

    /// Whether `d` keeps the layout within MAX × MAX.
    pub fn fits(&self, t: Tab, d: Drop) -> bool {
        let g = self.dropped(t, d);
        g.cols.len() <= MAX && g.cols.iter().all(|c| c.len() <= MAX)
    }

    /// Windows without tabs close, and columns without windows; their shares
    /// go with them.
    /// Column `c` is folded into a rail.
    pub fn is_folded(&self, c: usize) -> bool {
        self.cols.get(c).is_some_and(|col| col.iter().flat_map(|w| &w.tabs).any(|t| self.folded.contains(t)))
    }

    /// Fold column `c` into a rail, unless it is the last one open: something
    /// always has the room.
    pub fn fold(&mut self, c: usize) -> bool {
        let open = (0..self.cols.len()).filter(|&x| !self.is_folded(x)).count();
        let Some(t) = self.cols.get(c).and_then(|col| col.first()).and_then(|w| w.tabs.first()).copied() else { return false };
        if self.is_folded(c) || open < 2 {
            return false;
        }
        self.folded.push(t);
        true
    }

    /// Column `c` back to its width before it folded.
    pub fn unfold(&mut self, c: usize) {
        let Some(col) = self.cols.get(c) else { return };
        let here: Vec<Tab> = col.iter().flat_map(|w| w.tabs.iter().copied()).collect();
        self.folded.retain(|t| !here.contains(t));
    }

    fn prune(&mut self) {
        self.widths.resize(self.cols.len(), 0.0);
        self.heights.resize(self.cols.len(), Vec::new());
        for c in (0..self.cols.len()).rev() {
            self.heights[c].resize(self.cols[c].len(), 0.0);
            for r in (0..self.cols[c].len()).rev() {
                if self.cols[c][r].tabs.is_empty() {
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

    /// Every list as long as what it sizes and summing to 1. A new place (a
    /// zero share) makes its list even: the new window gets an equal part.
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

    /// Each tab once, and every window showing one of its own: a layout saved
    /// by an older build (or a tab added since) is mended, not trusted.
    pub fn mend(&mut self) {
        // A fold held by a tab no longer in a window lets go.
        let docked_now: Vec<Tab> = self.cols.iter().flatten().flat_map(|w| w.tabs.iter().copied()).collect();
        self.folded.retain(|t| docked_now.contains(t));
        // The bar: real tabs, once each, and none that is also in a window.
        let mut seen_bar = Vec::new();
        let docked: Vec<Tab> = self.cols.iter().flatten().flat_map(|w| w.tabs.iter().copied()).collect();
        self.bar.retain(|t| {
            let keep = Tab::ALL.contains(t) && !seen_bar.contains(t) && !docked.contains(t);
            seen_bar.push(*t);
            keep
        });
        let mut seen = Vec::new();
        for col in &mut self.cols {
            for w in col.iter_mut() {
                w.tabs.retain(|t| {
                    // A tab that is no longer one (Exec, Data) leaves.
                    let new = !seen.contains(t) && Tab::ALL.contains(t);
                    seen.push(*t);
                    new
                });
            }
        }
        self.prune();
        if self.cols.is_empty() {
            *self = Grid::default();
            return;
        }
        // More than MAX × MAX (a hand-edited store): the extras join the last place.
        while self.cols.len() > MAX {
            let extra = self.cols.pop().unwrap();
            self.widths.pop();
            self.heights.pop();
            let last = self.cols.last_mut().unwrap().last_mut().unwrap();
            last.tabs.extend(extra.into_iter().flat_map(|w| w.tabs));
        }
        for col in &mut self.cols {
            while col.len() > MAX {
                let extra = col.pop().unwrap();
                col.last_mut().unwrap().tabs.extend(extra.tabs);
            }
        }
        // A tab new since the layout was saved goes beside the tab before it
        // in Tab::ALL, where the default has it.
        for (i, t) in Tab::ALL.into_iter().enumerate() {
            if self.find(t).is_some() || self.bar.contains(&t) {
                continue;
            }
            let near = Tab::ALL[..i].iter().rev().find_map(|x| self.find(*x).map(|at| (at, *x)));
            match near {
                Some((at, x)) => {
                    let w = self.win_mut(at).unwrap();
                    let p = w.tabs.iter().position(|y| *y == x).map_or(w.tabs.len(), |p| p + 1);
                    w.tabs.insert(p, t);
                }
                None => self.cols[0][0].tabs.insert(0, t),
            }
        }
        for col in &mut self.cols {
            for w in col.iter_mut() {
                w.front = w.shown();
            }
        }
        self.fix_sizes();
    }

    /// Agents, Inputs, Files, in that order, in the window Inputs is in, with
    /// Agents in front - on every start, whatever a saved layout says: a
    /// layout saved earlier kept opening on Files and CONTEXT.md (operator,
    /// 2026-10-18).
    pub fn agents_first(&mut self) {
        // Cove opens on the agent, wherever the person put it: Agents is in
        // front of its window, and a layout without it gets it back at the
        // far left. The other tabs stay where they were put - until
        // 2026-12-09 Console, Files and the Editor were pulled in beside it
        // at every start, which undid any layout that separated them.
        if self.find(Tab::Agents).is_none() {
            if let Some(w) = self.win_mut((0, 0)) {
                w.tabs.insert(0, Tab::Agents);
            }
        }
        for col in &mut self.cols {
            for w in col.iter_mut() {
                w.front = w.shown();
            }
        }
        if let Some(at) = self.find(Tab::Agents) {
            self.win_mut(at).unwrap().front = Some(Tab::Agents);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The two-column default from before 2026-12-09: the drag tests' ground.
    pub(crate) fn two() -> Grid {
        let left = Win { tabs: vec![Tab::Agents, Tab::Console, Tab::Files, Tab::Editor], front: Some(Tab::Agents) };
        let right = Win { tabs: vec![Tab::App, Tab::Logs, Tab::Jobs, Tab::Environment, Tab::Plots, Tab::Viewer, Tab::Account], front: Some(Tab::App) };
        Grid { cols: vec![vec![left], vec![right]], widths: vec![0.6, 0.4], heights: vec![vec![1.0], vec![1.0]], bar: default_bar(), folded: Vec::new() }
    }

    fn tabs(g: &Grid) -> Vec<Vec<Vec<Tab>>> {
        g.cols.iter().map(|c| c.iter().map(|w| w.tabs.clone()).collect()).collect()
    }

    #[test]
    fn a_tab_dropped_on_a_window_joins_it() {
        let g = two().dropped(Tab::Plots, Drop::Join(0, 0));
        assert_eq!(g.find(Tab::Plots), Some((0, 0)));
        assert_eq!(g.win((0, 0)).unwrap().front, Some(Tab::Plots));
        assert!(!g.win((1, 0)).unwrap().tabs.contains(&Tab::Plots));
    }

    #[test]
    fn a_middle_column_opens_between_two_and_no_fourth() {
        let g = two().dropped(Tab::Plots, Drop::Col(1));
        assert_eq!(g.cols.len(), 3);
        assert_eq!(g.find(Tab::Plots), Some((1, 0)));
        assert!(g.widths.iter().all(|w| (*w - 1.0 / 3.0).abs() < 1e-4), "{:?}", g.widths);
        // A fourth column fits now (4×4); a fifth does not.
        let four = g.dropped(Tab::Viewer, Drop::Col(3));
        assert_eq!(four.cols.len(), 4);
        assert!(!four.fits(Tab::Environment, Drop::Col(4)), "4 columns at most");
        // The last tab out of a column closes it, and the others take its room.
        let back = g.dropped(Tab::Plots, Drop::Join(0, 0));
        assert_eq!(back.cols.len(), 2);
        assert!((back.widths.iter().sum::<f32>() - 1.0).abs() < 1e-4);
    }

    #[test]
    fn windows_stack_three_high_in_a_column() {
        let g = two().dropped(Tab::Plots, Drop::Row(1, 1)).dropped(Tab::Viewer, Drop::Row(1, 0));
        assert_eq!(tabs(&g)[1].len(), 3);
        assert_eq!(g.find(Tab::Viewer), Some((1, 0)));
        assert_eq!(g.find(Tab::Plots), Some((1, 2)));
        let four = g.dropped(Tab::Account, Drop::Row(1, 0));
        assert_eq!(tabs(&four)[1].len(), 4, "a fourth window in a column fits");
        assert!(!four.fits(Tab::Environment, Drop::Row(1, 0)), "4 windows a column at most");
        // Moving a window's only tab within its own column is not a new window.
        assert!(g.fits(Tab::Plots, Drop::Row(1, 0)));
    }

    #[test]
    fn a_2x2_layout_from_before_reads_back_as_the_same_windows() {
        let cells = [vec![Tab::Agents, Tab::Console, Tab::Files], vec![Tab::App], vec![Tab::Plots], vec![]];
        let front = [Some(Tab::Console), Some(Tab::App), Some(Tab::Plots), None];
        let g = Grid::from_corners(&cells, &front, Some(0.7));
        assert_eq!(g.cols.len(), 2);
        assert_eq!(g.find(Tab::Plots), Some((0, 1)));
        assert_eq!(g.win((0, 0)).unwrap().front, Some(Tab::Console));
        assert!((g.widths[0] - 0.7).abs() < 1e-4);
        // Every tab, once: the ones it lacked joined beside their neighbours.
        for t in Tab::ALL {
            assert!(g.find(t).is_some() != g.bar.contains(&t), "{t:?} in a window or the bar");
        }
    }

    #[test]
    fn agents_first_keeps_the_layout_and_fronts_the_agent() {
        let mut g = Grid::default();
        g.bring(Tab::Files, false);
        g.agents_first();
        assert_eq!(g, Grid::default(), "the default is left as it is");
        let mut moved = two().dropped(Tab::Agents, Drop::Col(2)).dropped(Tab::Files, Drop::Row(1, 1));
        let before = tabs(&moved);
        moved.agents_first();
        assert_eq!(tabs(&moved), before, "nothing is pulled together");
        assert_eq!(moved.win(moved.find(Tab::Agents).unwrap()).unwrap().front, Some(Tab::Agents));
    }

    #[test]
    fn the_default_is_agents_files_over_editor_and_app() {
        let mut g = Grid::default();
        assert_eq!(tabs(&g)[0], vec![vec![Tab::Agents]]);
        assert_eq!(tabs(&g)[1], vec![vec![Tab::Files, Tab::Tree], vec![Tab::Editor]]);
        assert_eq!(g.win((2, 0)).unwrap().front, Some(Tab::App));
        let before = g.clone();
        g.mend();
        assert_eq!(g, before, "mend leaves it as it is");
        for t in Tab::ALL {
            assert!(g.find(t).is_some() != g.bar.contains(&t), "{t:?} in a window or the bar");
        }
    }

    /// Jobs down to the bar and Messages up into a window: each is in one
    /// place, a layout saved without a bar reads with Messages in it, and
    /// the last tab in a window cannot leave.
    /// A column folds into a rail and back; the last one open never folds,
    /// and a fold follows its column when another column is dropped before it.
    #[test]
    fn a_column_folds_and_comes_back() {
        let mut g = two();
        assert!(g.fold(0) && g.is_folded(0) && !g.is_folded(1));
        assert!(!g.fold(1), "the last open column stays");
        let moved = g.dropped(Tab::Plots, Drop::Col(0));
        let c = moved.find(g.cols[0][0].tabs[0]).unwrap().0;
        assert!(c == 1 && moved.is_folded(1) && !moved.is_folded(0));
        g.unfold(0);
        assert!(!g.is_folded(0) && g.folded.is_empty());
    }

    #[test]
    fn a_tab_moves_between_a_window_and_the_bar() {
        let g = Grid::default();
        assert_eq!(g.bar, vec![Tab::Messages]);
        let g = g.to_bar(Tab::Jobs);
        assert_eq!(g.find(Tab::Jobs), None);
        assert_eq!(g.bar, vec![Tab::Messages, Tab::Jobs]);
        let g = g.dropped(Tab::Messages, Drop::Join(0, 0));
        assert_eq!(g.find(Tab::Messages), Some((0, 0)));
        assert_eq!(g.win((0, 0)).unwrap().front, Some(Tab::Messages));
        assert_eq!(g.bar, vec![Tab::Jobs]);
        let mut m = g.clone();
        m.mend();
        assert_eq!(m.bar, vec![Tab::Jobs], "mend keeps a tab in the bar out of the windows");
        assert_eq!(m.find(Tab::Jobs), None);
        let old: Grid = serde_json::from_str(r#"{"cols":[[{"tabs":["Agents"],"front":"Agents"}]],"widths":[1.0],"heights":[[1.0]]}"#).unwrap();
        assert_eq!(old.bar, vec![Tab::Messages]);
        let mut one = old.clone();
        one.mend();
        let only = Grid { cols: vec![vec![Win::of(Tab::Agents)]], widths: vec![1.0], heights: vec![vec![1.0]], bar: Vec::new(), folded: Vec::new() };
        assert!(!only.can_bar(Tab::Agents));
        assert_eq!(only.to_bar(Tab::Agents), only, "the last tab stays");
    }

    /// A layout saved with Install (removed 2026-12-03) loads without it.
    #[test]
    fn a_saved_install_tab_leaves() {
        let mut g = two();
        g.cols[1][0].tabs.insert(1, Tab::Install);
        g.mend();
        assert!(g.find(Tab::Install).is_none());
        assert_eq!(g.find(Tab::Environment), Some((1, 0)), "the rest stay");
    }

}

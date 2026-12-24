//! What rests on what, worked out from the catalog's own dependencies: how
//! much of the stack stands on each piece, what a change to one reaches, and
//! the longest chain a rebuild has to wait for. Plain numbers in and out, so
//! the Atlas (ui/atlas/map.rs, trace.rs) and Builds (ui/software/overview.rs)
//! say the same thing.

/// `up[k]`: what `k` is built on. `down[k]`: what is built on `k`.
pub struct Graph {
    pub up: Vec<Vec<u32>>,
    pub down: Vec<Vec<u32>>,
    /// Every node after what it is built on (a loop is cut where it closes).
    order: Vec<u32>,
}

/// Not reached at all (`Graph::hops`).
pub const FAR: u16 = u16::MAX;

impl Graph {
    pub fn new(mut up: Vec<Vec<u32>>) -> Graph {
        let n = up.len();
        for (k, v) in up.iter_mut().enumerate() {
            v.retain(|&x| (x as usize) < n && x as usize != k);
            v.sort_unstable();
            v.dedup();
        }
        let mut down = vec![Vec::new(); n];
        for (k, v) in up.iter().enumerate() {
            for &x in v {
                down[x as usize].push(k as u32);
            }
        }
        // Depth first with its own stack: the deepest chain is 20, but a
        // catalog is data, and a browser's stack is small.
        let mut order = Vec::with_capacity(n);
        let mut seen = vec![false; n];
        let mut stack: Vec<(u32, usize)> = Vec::new();
        for s in 0..n {
            if seen[s] {
                continue;
            }
            seen[s] = true;
            stack.push((s as u32, 0));
            while let Some((k, i)) = stack.last_mut() {
                match up[*k as usize].get(*i) {
                    Some(&x) => {
                        *i += 1;
                        if !seen[x as usize] {
                            seen[x as usize] = true;
                            stack.push((x, 0));
                        }
                    }
                    None => {
                        order.push(*k);
                        stack.pop();
                    }
                }
            }
        }
        Graph { up, down, order }
    }

    /// How many others stand on each node, directly or through others.
    ///
    /// A bit per node for 1,024 of them at a time, handed down from what is
    /// built on a node to the node: all 17,800 take a few hundred thousand
    /// steps each, and 2 MB, where one search per node took 17,800 searches.
    pub fn resting(&self) -> Vec<u32> {
        const W: usize = 16;
        let n = self.up.len();
        let mut out = vec![0u32; n];
        let mut bits = vec![[0u64; W]; n];
        for first in (0..n).step_by(W * 64) {
            bits.iter_mut().for_each(|b| *b = [0; W]);
            for k in first..(first + W * 64).min(n) {
                bits[k][(k - first) / 64] |= 1 << ((k - first) % 64);
            }
            // Once is enough without loops; the catalog has a few (10 on
            // 2026-12-23), so again until nothing changes.
            loop {
                let mut moved = false;
                for &k in self.order.iter().rev() {
                    let mine = bits[k as usize];
                    if mine == [0; W] {
                        continue;
                    }
                    for &x in &self.up[k as usize] {
                        let b = &mut bits[x as usize];
                        for w in 0..W {
                            let v = b[w] | mine[w];
                            moved |= v != b[w];
                            b[w] = v;
                        }
                    }
                }
                if !moved {
                    break;
                }
            }
            for (o, b) in out.iter_mut().zip(&bits) {
                *o += b.iter().map(|w| w.count_ones()).sum::<u32>();
            }
        }
        // Each reached itself.
        out.iter_mut().for_each(|o| *o -= 1);
        out
    }

    /// How many steps from `n` to everything it stands on (`down` false) or
    /// everything that stands on it (`down` true); FAR when there is no way.
    pub fn hops(&self, n: u32, down: bool) -> Vec<u16> {
        let next = if down { &self.down } else { &self.up };
        let mut d = vec![FAR; next.len()];
        let mut q = std::collections::VecDeque::from([n]);
        if let Some(x) = d.get_mut(n as usize) {
            *x = 0;
        }
        while let Some(k) = q.pop_front() {
            let Some(v) = next.get(k as usize) else { continue };
            for &x in v {
                if d[x as usize] == FAR {
                    d[x as usize] = d[k as usize] + 1;
                    q.push_back(x);
                }
            }
        }
        d
    }

    /// The chain that takes longest when each waits for what it is built on,
    /// first to last, given what each takes: a rebuild on any number of
    /// machines cannot finish sooner.
    pub fn longest(&self, secs: &[i64]) -> Vec<u32> {
        let n = self.up.len().min(secs.len());
        let mut at = vec![usize::MAX; self.up.len()];
        for (p, &k) in self.order.iter().enumerate() {
            at[k as usize] = p;
        }
        let mut total = vec![0i64; self.up.len()];
        let mut via: Vec<Option<u32>> = vec![None; self.up.len()];
        for &k in &self.order {
            let k = k as usize;
            let mut best = 0;
            for &x in self.up[k].iter().filter(|&&x| at[x as usize] < at[k]) {
                if total[x as usize] > best {
                    best = total[x as usize];
                    via[k] = Some(x);
                }
            }
            total[k] = best + secs.get(k).copied().unwrap_or(0).max(0);
        }
        let mut last_to_first: Vec<u32> = Vec::new();
        let mut k = (0..n).max_by_key(|&k| total[k]).filter(|&k| total[k] > 0).map(|k| k as u32);
        while let Some(x) = k {
            if secs[x as usize] > 0 {
                last_to_first.push(x);
            }
            k = via[x as usize];
        }
        last_to_first.reverse();
        last_to_first
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 0 the floor; 1 and 2 on it; 3 on both; 4 on 3.
    fn diamond() -> Graph {
        Graph::new(vec![vec![], vec![0], vec![0], vec![1, 2], vec![3]])
    }

    #[test]
    fn a_shared_dependent_is_counted_once() {
        assert_eq!(diamond().resting(), [4, 2, 2, 1, 0]);
    }

    #[test]
    fn counting_all_at_once_agrees_with_searching_from_each() {
        // 3,000 nodes, past one block of 1,024, with loops in it.
        let n = 3000u32;
        let up = (0..n).map(|k| if k % 7 == 0 { vec![] } else { vec![k / 2, k / 3, (k * 31) % n] }).collect();
        let g = Graph::new(up);
        let all = g.resting();
        for k in (0..n).step_by(97) {
            let one = g.hops(k, true).iter().filter(|&&h| h != FAR && h > 0).count();
            assert_eq!(all[k as usize] as usize, one, "node {k}");
        }
    }

    #[test]
    fn hops_go_both_ways() {
        let g = diamond();
        assert_eq!(g.hops(3, false), [2, 1, 1, 0, FAR]);
        assert_eq!(g.hops(1, true), [FAR, 0, FAR, 1, 2]);
    }

    #[test]
    fn the_longest_chain_goes_through_the_slowest_and_survives_a_loop() {
        assert_eq!(diamond().longest(&[5, 1, 9, 2, 1]), [0, 2, 3, 4]);
        let loopy = Graph::new(vec![vec![1], vec![0], vec![1]]);
        assert!(!loopy.longest(&[3, 3, 3]).is_empty());
        assert!(diamond().longest(&[0; 5]).is_empty());
    }
}

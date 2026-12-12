//! Several cursors at once (operator, 2026-12-12: "anywhere in cove where we
//! restrict the user in a way a normal IDE wouldnt"). egui's text box holds
//! one selection, so the others are kept beside it as (anchor, cursor) in
//! chars; while there are any, ide.rs `smart_keys` turns each typing key into
//! an `Op` and applies it to every selection here, and the text box only
//! draws. The first selection given is egui's own and comes back first.
//!
//! Keys, as VS Code has them: Ctrl+D the next match of the selection (the
//! word, first), Ctrl+Shift+L every match, Alt+click a cursor there,
//! Ctrl+Alt+Up/Down a cursor on the line above or below, Esc or a plain
//! click back to one.

pub type Sel = (usize, usize);

#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    /// Typed or pasted text, in place of each selection; one line each when
    /// the paste has as many lines as there are cursors.
    Insert(String),
    /// Enter: a new line carrying each line's own indent.
    Newline,
    Back,
    Del,
    /// Left/Right (by word with Ctrl), Up/Down, Home/End; `true` extends.
    Left(bool, bool),
    Right(bool, bool),
    Up(bool),
    Down(bool),
    Home(bool),
    End(bool),
}

fn line_start(c: &[char], at: usize) -> usize {
    c[..at.min(c.len())].iter().rposition(|&x| x == '\n').map_or(0, |i| i + 1)
}

fn line_end(c: &[char], at: usize) -> usize {
    c[at.min(c.len())..].iter().position(|&x| x == '\n').map_or(c.len(), |i| at + i)
}

fn word(x: char) -> bool {
    x.is_alphanumeric() || x == '_'
}

/// Selections sorted, overlapping ones joined; the first given stays first
/// (or the one it joined).
pub fn tidy(sels: &[Sel], len: usize) -> Vec<Sel> {
    let clamp = |(a, c): Sel| (a.min(len), c.min(len));
    let mut v: Vec<(Sel, bool)> = sels.iter().enumerate().map(|(i, s)| (clamp(*s), i == 0)).collect();
    v.sort_by_key(|((a, c), _)| (*a.min(c), *a.max(c)));
    let mut out: Vec<(Sel, bool)> = Vec::new();
    for (s, p) in v {
        let (lo, hi) = (s.0.min(s.1), s.0.max(s.1));
        if let Some(((pa, pc), pp)) = out.last_mut() {
            let (plo, phi) = (*pa.min(pc), *pa.max(pc));
            if lo < phi || (lo == plo && hi == phi) || (lo == phi && lo == hi) {
                let (nlo, nhi) = (plo, phi.max(hi));
                // Keep the joined selection's direction.
                (*pa, *pc) = if *pa <= *pc { (nlo, nhi) } else { (nhi, nlo) };
                *pp |= p;
                continue;
            }
        }
        out.push((s, p));
    }
    let first = out.iter().position(|(_, p)| *p).unwrap_or(0);
    let mut sels: Vec<Sel> = out.into_iter().map(|(s, _)| s).collect();
    let s = sels.remove(first);
    sels.insert(0, s);
    sels
}

/// One key over every selection: the new text and selections, the first
/// still egui's.
pub fn apply(text: &str, sels: &[Sel], op: &Op) -> (String, Vec<Sel>) {
    let c: Vec<char> = text.chars().collect();
    let sels = tidy(sels, c.len());
    let n = sels.len();
    // Edits run left to right; `order` maps back to the caller's order.
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by_key(|&i| sels[i].0.min(sels[i].1));
    let pasted: Option<Vec<&str>> = match op {
        Op::Insert(s) if n > 1 && s.trim_end_matches('\n').split('\n').count() == n => Some(s.trim_end_matches('\n').split('\n').collect()),
        _ => None,
    };
    match op {
        Op::Insert(_) | Op::Newline | Op::Back | Op::Del => {
            let mut out: Vec<char> = Vec::with_capacity(c.len());
            let mut done = 0usize;
            let mut next = vec![(0usize, 0usize); n];
            for (k, &i) in order.iter().enumerate() {
                let (a, b) = (sels[i].0.min(sels[i].1), sels[i].0.max(sels[i].1));
                let (from, to, put): (usize, usize, Vec<char>) = match op {
                    Op::Insert(s) => (a, b, pasted.as_ref().map_or_else(|| s.chars().collect(), |p| p[k].chars().collect())),
                    Op::Newline => {
                        let ls = line_start(&c, a);
                        let indent: Vec<char> = c[ls..].iter().take_while(|x| **x == ' ' || **x == '\t').copied().collect();
                        let mut v = vec!['\n'];
                        v.extend(indent.into_iter().take(a - ls));
                        (a, b, v)
                    }
                    Op::Back if a == b => (a.saturating_sub(1), b, Vec::new()),
                    Op::Del if a == b => (a, (b + 1).min(c.len()), Vec::new()),
                    _ => (a, b, Vec::new()),
                };
                let from = from.max(done);
                out.extend_from_slice(&c[done..from]);
                out.extend(put);
                let at = out.len();
                next[i] = (at, at);
                done = to.max(from);
            }
            out.extend_from_slice(&c[done.min(c.len())..]);
            let t: String = out.into_iter().collect();
            let len = t.chars().count();
            (t, tidy(&next, len))
        }
        _ => {
            let moved: Vec<Sel> = sels
                .iter()
                .map(|&(a, cur)| {
                    let (lo, hi) = (a.min(cur), a.max(cur));
                    let (to, extend) = match *op {
                        // Plain Left/Right over a selection lands on its edge.
                        Op::Left(false, false) if lo != hi => (lo, false),
                        Op::Right(false, false) if lo != hi => (hi, false),
                        Op::Left(by_word, e) => {
                            let mut p = cur.saturating_sub(1);
                            if by_word {
                                while p > 0 && !word(c[p]) {
                                    p -= 1;
                                }
                                while p > 0 && word(c[p - 1]) {
                                    p -= 1;
                                }
                            }
                            (p.min(cur), e)
                        }
                        Op::Right(by_word, e) => {
                            let mut p = (cur + 1).min(c.len());
                            if by_word {
                                p = cur;
                                while p < c.len() && !word(c[p]) {
                                    p += 1;
                                }
                                while p < c.len() && word(c[p]) {
                                    p += 1;
                                }
                            }
                            (p, e)
                        }
                        Op::Up(e) | Op::Down(e) => {
                            let ls = line_start(&c, cur);
                            let col = cur - ls;
                            let target = if matches!(op, Op::Up(_)) {
                                if ls == 0 { None } else { Some(line_start(&c, ls - 1)) }
                            } else {
                                let le = line_end(&c, cur);
                                if le >= c.len() { None } else { Some(le + 1) }
                            };
                            match target {
                                Some(t) => ((t + col).min(line_end(&c, t)), e),
                                None => (if matches!(op, Op::Up(_)) { 0 } else { c.len() }, e),
                            }
                        }
                        Op::Home(e) => {
                            let ls = line_start(&c, cur);
                            let first = ls + c[ls..].iter().take_while(|x| **x == ' ' || **x == '\t').count();
                            (if cur == first { ls } else { first }, e)
                        }
                        Op::End(e) => (line_end(&c, cur), e),
                        _ => (cur, false),
                    };
                    if extend { (a, to) } else { (to, to) }
                })
                .collect();
            (text.to_owned(), tidy(&moved, c.len()))
        }
    }
}

/// Every place `needle` occurs, as selections. A needle that is a word
/// matches only whole words, as in VS Code: `b` is not the b in `1b`
/// (headless test, 2026-12-12).
pub fn matches(text: &str, needle: &str) -> Vec<Sel> {
    if needle.is_empty() {
        return Vec::new();
    }
    let whole = needle.chars().all(word);
    let mut v = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find(needle) {
        let b = from + i;
        let e = b + needle.len();
        from = e;
        if whole && (text[..b].chars().next_back().is_some_and(word) || text[e..].chars().next().is_some_and(word)) {
            continue;
        }
        let a = text[..b].chars().count();
        v.push((a, a + needle.chars().count()));
    }
    v
}

/// Ctrl+D: the next match of the newest selection's text after the last
/// one (round to the start), unless every match is taken already.
pub fn next_match(text: &str, sels: &[Sel]) -> Option<Sel> {
    let &(a, b) = sels.first()?;
    let needle: String = text.chars().skip(a.min(b)).take(a.abs_diff(b)).collect();
    let all = matches(text, &needle);
    let taken = |m: &Sel| sels.iter().any(|s| (s.0.min(s.1), s.0.max(s.1)) == *m);
    let after = sels.iter().map(|s| s.0.max(s.1)).max().unwrap_or(0);
    all.iter().find(|m| m.0 >= after && !taken(m)).or_else(|| all.iter().find(|m| !taken(m))).copied()
}

/// Ctrl+Alt+Up/Down: a cursor on the line above the highest (or below the
/// lowest), in the same column, or None at the edge.
pub fn cursor_beside(text: &str, sels: &[Sel], up: bool) -> Option<Sel> {
    let c: Vec<char> = text.chars().collect();
    let at = if up { sels.iter().map(|s| s.1).min()? } else { sels.iter().map(|s| s.1).max()? };
    let ls = line_start(&c, at);
    let col = at - ls;
    let t = if up {
        if ls == 0 {
            return None;
        }
        line_start(&c, ls - 1)
    } else {
        let le = line_end(&c, at);
        if le >= c.len() {
            return None;
        }
        le + 1
    };
    let p = (t + col).min(line_end(&c, t));
    Some((p, p))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_goes_to_every_cursor() {
        let (t, s) = apply("ab\nab", &[(1, 1), (4, 4)], &Op::Insert("X".into()));
        assert_eq!((t.as_str(), s.clone()), ("aXb\naXb", vec![(2, 2), (6, 6)]));
        let (t, s) = apply(&t, &s, &Op::Back);
        assert_eq!((t.as_str(), s), ("ab\nab", vec![(1, 1), (4, 4)]));
        // Selections are replaced; the primary stays first even when later.
        let (t, s) = apply("foo foo", &[(4, 7), (0, 3)], &Op::Insert("bar".into()));
        assert_eq!((t.as_str(), s), ("bar bar", vec![(7, 7), (3, 3)]));
        // A paste with one line per cursor gives each its own.
        let (t, _) = apply("a\nb", &[(1, 1), (3, 3)], &Op::Insert("1\n2\n".into()));
        assert_eq!(t, "a1\nb2");
        // Enter keeps each line's indent.
        let (t, _) = apply("  x\n    y", &[(3, 3), (9, 9)], &Op::Newline);
        assert_eq!(t, "  x\n  \n    y\n    ");
        // Delete, and two cursors that meet become one.
        let (t, s) = apply("abc", &[(0, 0), (1, 1)], &Op::Del);
        assert_eq!((t.as_str(), s), ("c", vec![(0, 0)]));
    }

    #[test]
    fn cursors_move_together_and_join() {
        let (_, s) = apply("ab\nab", &[(0, 0), (3, 3)], &Op::End(false));
        assert_eq!(s, vec![(2, 2), (5, 5)]);
        let (_, s) = apply("ab\nab", &[(2, 2), (5, 5)], &Op::Left(false, true));
        assert_eq!(s, vec![(2, 1), (5, 4)]);
        let (_, s) = apply("a\nb", &[(1, 1), (3, 3)], &Op::Up(false));
        assert_eq!(s, vec![(0, 0), (1, 1)], "the top one stops at the start; both kept apart");
        let (_, s) = apply("one two", &[(0, 0)], &Op::Right(true, false));
        assert_eq!(s, vec![(3, 3)]);
        assert_eq!(tidy(&[(0, 0), (0, 0), (3, 1)], 5), vec![(0, 0), (3, 1)]);
    }

    #[test]
    fn matches_for_ctrl_d_and_cursors_beside() {
        let t = "x = x + x";
        assert_eq!(matches(t, "x"), vec![(0, 1), (4, 5), (8, 9)]);
        assert_eq!(matches("b <- 1b + b_2 + b", "b"), vec![(0, 1), (16, 17)], "whole words only");
        assert_eq!(matches("a.b a.b", "a.b"), vec![(0, 3), (4, 7)], "not a word: anywhere");
        assert_eq!(next_match(t, &[(0, 1)]), Some((4, 5)));
        assert_eq!(next_match(t, &[(4, 5), (0, 1)]), Some((8, 9)));
        assert_eq!(next_match(t, &[(8, 9), (4, 5), (0, 1)]), None, "all taken");
        assert_eq!(next_match("é x é", &[(0, 1)]), Some((4, 5)), "counted in chars");
        assert_eq!(cursor_beside("abc\nd\nxyz", &[(2, 2)], false), Some((5, 5)), "clamped to a short line");
        assert_eq!(cursor_beside("abc\nd", &[(2, 2)], true), None);
    }
}

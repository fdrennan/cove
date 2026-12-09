//! Vim's keys in the editor, switched on and off from the editor's bar or
//! with Alt+V (operator, 2026-12-09: "need to be able to toggle vim in
//! cove"). A pure state machine over the text and a cursor in characters, as
//! editkeys.rs is: ide.rs feeds it the keys before the editor sees them and
//! puts the text and the cursor back. Insert mode is the editor as it always
//! is (completion, pairs, Enter's indent); Esc leaves it.
//!
//! Normal mode: counts; h j k l, w b e, 0 ^ $, gg G, arrows; i a I A o O;
//! x X s S D C, dd cc yy, d c y with any motion above; p P; r<char>; J; u and
//! Ctrl+R; v and V with d x y c >; :w :wq :x :q and :<line>.

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Visual,
    VisualLine,
}

impl Mode {
    /// As the editor's bar shows it.
    pub fn word(self) -> &'static str {
        match self {
            Mode::Normal => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Visual => "VISUAL",
            Mode::VisualLine => "V-LINE",
        }
    }
}

/// A key as vim reads it: typed characters, and the few named keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Char(char),
    Esc,
    Enter,
    Backspace,
    Redo,
}

/// What a key did: the text when it changed, where the cursor is, and
/// whether the file should be saved (:w).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Out {
    pub text: Option<String>,
    pub cursor: usize,
    pub save: bool,
}

#[derive(Clone, Debug, Default)]
pub struct Vim {
    pub mode: Mode,
    /// Count and operator typed so far ("2d", "g", "r").
    pending: String,
    /// The last yank or delete, and whether it was whole lines.
    reg: (String, bool),
    undo: Vec<(String, usize)>,
    redo: Vec<(String, usize)>,
    /// Where a visual selection started.
    pub anchor: usize,
    /// The ':' command being typed, shown in the bar.
    pub cmd: Option<String>,
    /// The editor holding these keys' undo, where vim's cursor is, and the
    /// selection drawn for it; a different selection in the editor means
    /// the mouse moved it.
    pub doc: Option<eframe::egui::Id>,
    pub at: usize,
    pub shown: (usize, usize),
}

impl Vim {
    /// The selection that draws vim's cursor: a block on one character in
    /// normal mode, the characters or whole lines in visual.
    pub fn show(&mut self, text: &str) -> (usize, usize) {
        let c: Vec<char> = text.chars().collect();
        let at = self.at.min(c.len());
        self.shown = match self.mode {
            Mode::Insert => (at, at),
            Mode::Normal => (at, if at < c.len() && c[at] != '\n' { at + 1 } else { at }),
            Mode::Visual => (self.anchor.min(at), (self.anchor.max(at) + 1).min(c.len())),
            Mode::VisualLine => (line_start(&c, self.anchor.min(at)), line_end(&c, self.anchor.max(at))),
        };
        self.shown
    }

    /// The editor's selection, read back: vim's own when it is the one drawn,
    /// otherwise where a click put the cursor or the span a drag selected.
    pub fn follow(&mut self, text: &str, secondary: usize, primary: usize) {
        if (secondary.min(primary), secondary.max(primary)) == self.shown {
            return;
        }
        let c: Vec<char> = text.chars().collect();
        if self.mode == Mode::Insert {
            self.at = primary;
        } else if secondary != primary {
            self.mode = Mode::Visual;
            // The selection's end is past its last character; vim's cursor is on it.
            (self.anchor, self.at) = if primary > secondary { (secondary, primary - 1) } else { (secondary - 1, primary) };
        } else {
            if self.mode != Mode::Normal {
                self.mode = Mode::Normal;
            }
            self.at = rest(&c, primary);
        }
    }
}

fn line_start(c: &[char], at: usize) -> usize {
    c[..at.min(c.len())].iter().rposition(|&x| x == '\n').map_or(0, |i| i + 1)
}

fn line_end(c: &[char], at: usize) -> usize {
    c[at.min(c.len())..].iter().position(|&x| x == '\n').map_or(c.len(), |i| at + i)
}

/// Where a normal-mode cursor may rest: on a character of its line, never
/// on the newline after it (an empty line is the exception).
pub fn rest(c: &[char], at: usize) -> usize {
    let at = at.min(c.len());
    let (ls, le) = (line_start(c, at), line_end(c, at));
    if at >= le && le > ls { le - 1 } else { at }
}

#[derive(PartialEq, Clone, Copy)]
enum Class {
    Space,
    Word,
    Punct,
}

fn class(ch: char) -> Class {
    if ch.is_whitespace() {
        Class::Space
    } else if ch.is_alphanumeric() || ch == '_' {
        Class::Word
    } else {
        Class::Punct
    }
}

fn word_forward(c: &[char], mut at: usize) -> usize {
    if at >= c.len() {
        return c.len();
    }
    let k = class(c[at]);
    if k != Class::Space {
        while at < c.len() && class(c[at]) == k {
            at += 1;
        }
    }
    while at < c.len() && class(c[at]) == Class::Space {
        at += 1;
    }
    at
}

fn word_back(c: &[char], mut at: usize) -> usize {
    while at > 0 && class(c[at - 1]) == Class::Space {
        at -= 1;
    }
    if at == 0 {
        return 0;
    }
    let k = class(c[at - 1]);
    while at > 0 && class(c[at - 1]) == k {
        at -= 1;
    }
    at
}

fn word_end(c: &[char], at: usize) -> usize {
    let mut at = (at + 1).min(c.len());
    while at < c.len() && class(c[at]) == Class::Space {
        at += 1;
    }
    if at >= c.len() {
        return c.len().saturating_sub(1);
    }
    let k = class(c[at]);
    while at + 1 < c.len() && class(c[at + 1]) == k {
        at += 1;
    }
    at
}

/// The start of line `n` (0-based), clamped to the last line.
fn line_at(c: &[char], n: usize) -> usize {
    let mut at = 0;
    for _ in 0..n {
        match c[at..].iter().position(|&x| x == '\n') {
            Some(i) => at += i + 1,
            None => break,
        }
    }
    at
}

fn first_blank(c: &[char], ls: usize) -> usize {
    let le = line_end(c, ls);
    (ls..le).find(|&i| !c[i].is_whitespace()).unwrap_or(le)
}

/// A motion's target, and how an operator takes it: inclusive of the
/// target character, or whole lines.
struct Motion {
    to: usize,
    inclusive: bool,
    lines: bool,
}

fn motion(c: &[char], at: usize, key: &str, count: usize, counted: bool) -> Option<Motion> {
    let (ls, le) = (line_start(c, at), line_end(c, at));
    let col = at - ls;
    let m = |to, inclusive, lines| Some(Motion { to, inclusive, lines });
    match key {
        "h" => m(at.saturating_sub(count).max(ls), false, false),
        "l" => m((at + count).min(le), false, false),
        "j" | "k" => {
            let mut s = ls;
            for _ in 0..count {
                s = if key == "j" {
                    let e = line_end(c, s);
                    if e >= c.len() { break } else { e + 1 }
                } else if s == 0 {
                    break;
                } else {
                    line_start(c, s - 1)
                };
            }
            m((s + col).min(line_end(c, s)), false, true)
        }
        "w" => m((0..count).fold(at, |a, _| word_forward(c, a)), false, false),
        "b" => m((0..count).fold(at, |a, _| word_back(c, a)), false, false),
        "e" => m((0..count).fold(at, |a, _| word_end(c, a)), true, false),
        "0" => m(ls, false, false),
        "^" => m(first_blank(c, ls), false, false),
        "$" => m(le.saturating_sub(1).max(ls), true, false),
        "G" => m(if counted { line_at(c, count - 1) } else { line_start(c, c.len()) }, false, true),
        "gg" => m(line_at(c, if counted { count - 1 } else { 0 }), false, true),
        _ => None,
    }
}

/// [from, to) of whole lines covering a and b, with the newline after them.
fn whole_lines(c: &[char], a: usize, b: usize) -> (usize, usize) {
    let (lo, hi) = (a.min(b), a.max(b));
    let s = line_start(c, lo);
    let e = line_end(c, hi);
    if e < c.len() {
        (s, e + 1)
    } else {
        // The last line: take the newline before it instead, if there is one.
        (if s > 0 { s - 1 } else { 0 }, e)
    }
}

impl Vim {
    fn keep(&mut self, text: &str, at: usize) {
        self.undo.push((text.to_owned(), at));
        if self.undo.len() > 200 {
            self.undo.remove(0);
        }
        self.redo.clear();
    }

    /// Insert mode begins: the text as it was is one step of undo.
    fn insert(&mut self, text: &str, at: usize) {
        self.keep(text, at);
        self.mode = Mode::Insert;
    }

    /// One key at `cursor` in `text`.
    pub fn key(&mut self, text: &str, cursor: usize, k: Key) -> Out {
        let c: Vec<char> = text.chars().collect();
        let at = cursor.min(c.len());
        let same = |cursor| Out { text: None, cursor, save: false };
        if self.mode == Mode::Insert {
            if k == Key::Esc {
                self.mode = Mode::Normal;
                let ls = line_start(&c, at);
                return same(rest(&c, if at > ls { at - 1 } else { at }));
            }
            return same(at);
        }
        // A ':' command being typed.
        if let Some(cmd) = &mut self.cmd {
            match k {
                Key::Char(ch) => cmd.push(ch),
                Key::Backspace => {
                    if cmd.pop().is_none() {
                        self.cmd = None;
                    }
                }
                Key::Esc => self.cmd = None,
                Key::Enter => {
                    let cmd = self.cmd.take().unwrap_or_default();
                    let cmd = cmd.trim();
                    if let Ok(n) = cmd.parse::<usize>() {
                        return same(first_blank(&c, line_at(&c, n.max(1) - 1)));
                    }
                    return Out { text: None, cursor: at, save: matches!(cmd, "w" | "wq" | "x" | "w!" | "wq!") };
                }
                Key::Redo => {}
            }
            return same(at);
        }
        let ch = match k {
            Key::Esc => {
                self.pending.clear();
                if matches!(self.mode, Mode::Visual | Mode::VisualLine) {
                    self.mode = Mode::Normal;
                }
                return same(rest(&c, at));
            }
            Key::Redo => {
                self.pending.clear();
                return match self.redo.pop() {
                    Some((t, p)) => {
                        self.undo.push((text.to_owned(), at));
                        Out { cursor: p, text: Some(t), save: false }
                    }
                    None => same(at),
                };
            }
            Key::Enter => 'j',
            Key::Backspace => 'h',
            Key::Char(ch) => ch,
        };
        // r<char>: the character under the cursor replaced.
        if self.pending.ends_with('r') {
            self.pending.clear();
            if at < c.len() && c[at] != '\n' {
                self.keep(text, at);
                let mut c = c;
                c[at] = ch;
                return Out { text: Some(c.into_iter().collect()), cursor: at, save: false };
            }
            return same(at);
        }
        if ch.is_ascii_digit() && (ch != '0' || self.pending.chars().last().is_some_and(|p| p.is_ascii_digit())) {
            self.pending.push(ch);
            return same(at);
        }
        let digits: String = self.pending.chars().take_while(|d| d.is_ascii_digit()).collect();
        let counted = !digits.is_empty();
        let count = digits.parse::<usize>().unwrap_or(1).max(1);
        let op = self.pending[digits.len()..].to_owned();
        let key = if op.ends_with('g') && ch == 'g' { "gg".to_owned() } else { ch.to_string() };
        let op = if key == "gg" { op.trim_end_matches('g').to_owned() } else { op };
        if ch == 'g' && !op.ends_with('g') && key != "gg" {
            self.pending.push('g');
            return same(at);
        }
        if matches!(self.mode, Mode::Visual | Mode::VisualLine) {
            return self.visual(text, &c, at, &key, count, counted);
        }
        // An operator waiting for its motion.
        if let Some(o) = op.chars().next().filter(|o| matches!(o, 'd' | 'c' | 'y')) {
            self.pending.clear();
            let (from, to, lines) = if key == o.to_string() {
                let e = line_at(&c, c[..line_start(&c, at)].iter().filter(|&&x| x == '\n').count() + count - 1);
                let (s, e) = whole_lines(&c, at, e);
                (s, e, true)
            } else {
                // cw changes to the end of the word, as vim does.
                let key = if o == 'c' && key == "w" { "e".to_owned() } else { key };
                let Some(m) = motion(&c, at, &key, count, counted) else { return same(at) };
                if m.lines {
                    let (s, e) = whole_lines(&c, at, m.to);
                    (s, e, true)
                } else {
                    let (lo, hi) = (at.min(m.to), at.max(m.to));
                    (lo, if m.inclusive { (hi + 1).min(c.len()) } else { hi }, false)
                }
            };
            return self.operate(text, &c, o, from, to, lines, at);
        }
        self.pending.clear();
        if let Some(m) = motion(&c, at, &key, count, counted) {
            let to = if key == "gg" || key == "G" { first_blank(&c, m.to) } else { m.to };
            return same(rest(&c, to));
        }
        let (ls, le) = (line_start(&c, at), line_end(&c, at));
        let edited = |vim: &mut Vim, c: Vec<char>, cursor: usize| {
            vim.keep(text, at);
            Out { text: Some(c.into_iter().collect()), cursor, save: false }
        };
        match ch {
            'd' | 'c' | 'y' => {
                self.pending = format!("{digits}{ch}");
                same(at)
            }
            'r' => {
                self.pending = "r".into();
                same(at)
            }
            ':' => {
                self.cmd = Some(String::new());
                same(at)
            }
            'i' => {
                self.insert(text, at);
                same(at)
            }
            'a' => {
                self.insert(text, at);
                same((at + 1).min(le))
            }
            'I' => {
                self.insert(text, at);
                same(first_blank(&c, ls))
            }
            'A' => {
                self.insert(text, at);
                same(le)
            }
            'o' | 'O' => {
                let indent: String = c[ls..le].iter().take_while(|x| **x == ' ' || **x == '\t').collect();
                let mut c2 = c.clone();
                let (pos, cur) = if ch == 'o' { (le, le + 1 + indent.chars().count()) } else { (ls, ls + indent.chars().count()) };
                let ins: Vec<char> = if ch == 'o' { format!("\n{indent}").chars().collect() } else { format!("{indent}\n").chars().collect() };
                c2.splice(pos..pos, ins);
                self.insert(text, at);
                Out { text: Some(c2.into_iter().collect()), cursor: cur, save: false }
            }
            'x' | 's' => {
                let to = (at + count).min(le);
                if to == at {
                    return if ch == 's' { self.insert(text, at); same(at) } else { same(at) };
                }
                self.operate(text, &c, if ch == 'x' { 'd' } else { 'c' }, at, to, false, at)
            }
            'X' => {
                let from = at.saturating_sub(count).max(ls);
                if from == at {
                    return same(at);
                }
                self.operate(text, &c, 'd', from, at, false, from)
            }
            'D' | 'C' => self.operate(text, &c, if ch == 'D' { 'd' } else { 'c' }, at, le, false, at),
            'S' => {
                let s = first_blank(&c, ls);
                self.operate(text, &c, 'c', s, le, false, s)
            }
            'J' => {
                if le >= c.len() {
                    return same(at);
                }
                let mut e = le + 1;
                while e < c.len() && (c[e] == ' ' || c[e] == '\t') {
                    e += 1;
                }
                let mut c2 = c.clone();
                c2.splice(le..e, [' ']);
                edited(self, c2, le)
            }
            'p' | 'P' => {
                let (t, lines) = self.reg.clone();
                if t.is_empty() {
                    return same(at);
                }
                let t: String = t.repeat(count);
                let mut c2 = c.clone();
                if lines {
                    let body = t.strip_suffix('\n').unwrap_or(&t);
                    let (pos, ins) = if ch == 'P' {
                        (ls, format!("{body}\n"))
                    } else if le < c.len() {
                        (le + 1, format!("{body}\n"))
                    } else {
                        (le, format!("\n{body}"))
                    };
                    let start = if ch == 'p' && le >= c.len() { le + 1 } else { pos };
                    c2.splice(pos..pos, ins.chars());
                    let start = first_blank(&c2, start.min(c2.len()));
                    edited(self, c2, start)
                } else {
                    let pos = if ch == 'p' && le > ls { (at + 1).min(le) } else { at };
                    let n = t.chars().count();
                    c2.splice(pos..pos, t.chars());
                    edited(self, c2, pos + n - 1)
                }
            }
            'u' => match self.undo.pop() {
                Some((t, p)) => {
                    self.redo.push((text.to_owned(), at));
                    Out { cursor: rest(&t.chars().collect::<Vec<_>>(), p), text: Some(t), save: false }
                }
                None => same(at),
            },
            'v' => {
                self.mode = Mode::Visual;
                self.anchor = at;
                same(at)
            }
            'V' => {
                self.mode = Mode::VisualLine;
                self.anchor = at;
                same(at)
            }
            _ => same(at),
        }
    }

    fn visual(&mut self, text: &str, c: &[char], at: usize, key: &str, count: usize, counted: bool) -> Out {
        self.pending.clear();
        let lines = self.mode == Mode::VisualLine;
        let (from, to) = if lines { whole_lines(c, self.anchor, at) } else { (self.anchor.min(at), (self.anchor.max(at) + 1).min(c.len())) };
        let same = |cursor| Out { text: None, cursor, save: false };
        match key {
            "v" | "V" => {
                let want = if key == "v" { Mode::Visual } else { Mode::VisualLine };
                self.mode = if self.mode == want { Mode::Normal } else { want };
                same(at)
            }
            "d" | "x" => {
                self.mode = Mode::Normal;
                self.operate(text, c, 'd', from, to, lines, from)
            }
            "c" | "s" => {
                self.mode = Mode::Normal;
                self.operate(text, c, 'c', from, to, lines, from)
            }
            "y" => {
                self.mode = Mode::Normal;
                self.operate(text, c, 'y', from, to, lines, self.anchor.min(at))
            }
            ">" | "<" => {
                self.mode = Mode::Normal;
                let (s, e) = whole_lines(c, self.anchor, at);
                let body: String = c[s..e].iter().collect();
                let out: Vec<String> = body.split('\n').map(|l| if l.is_empty() { l.to_owned() } else if key == ">" { format!("    {l}") } else { l.strip_prefix("    ").or_else(|| l.strip_prefix('\t')).unwrap_or(l).to_owned() }).collect();
                let mut c2 = c.to_vec();
                c2.splice(s..e, out.join("\n").chars());
                self.keep(text, at);
                let cursor = first_blank(&c2, s);
                Out { text: Some(c2.into_iter().collect()), cursor, save: false }
            }
            _ => match motion(c, at, key, count, counted) {
                Some(m) => same(rest(c, m.to)),
                None => same(at),
            },
        }
    }

    /// d, c or y over [from, to).
    #[allow(clippy::too_many_arguments)]
    fn operate(&mut self, text: &str, c: &[char], op: char, from: usize, to: usize, lines: bool, back: usize) -> Out {
        let (from, to) = (from.min(c.len()), to.min(c.len()));
        let mut taken: String = c[from..to].iter().collect();
        if lines && !taken.ends_with('\n') {
            // The last line, taken with the newline before it.
            taken = format!("{}\n", taken.strip_prefix('\n').unwrap_or(&taken));
        }
        self.reg = (taken, lines);
        if op == 'y' {
            return Out { text: None, cursor: rest(c, back), save: false };
        }
        let mut c2 = c.to_vec();
        if op == 'c' && lines {
            // cc keeps the line, empty, at its indent.
            let s = line_start(c, from.min(to.saturating_sub(1)));
            let indent: String = c[s..].iter().take_while(|x| **x == ' ' || **x == '\t').collect();
            let (ls, le) = (line_start(c, from), line_end(c, to.saturating_sub(1).max(from)));
            c2.splice(ls..le, indent.chars());
            self.insert(text, back);
            return Out { text: Some(c2.into_iter().collect()), cursor: ls + indent.chars().count(), save: false };
        }
        c2.drain(from..to);
        if op == 'c' {
            self.insert(text, back);
            return Out { text: Some(c2.into_iter().collect()), cursor: from, save: false };
        }
        self.keep(text, back);
        let cursor = if lines { first_blank(&c2, line_start(&c2, from.min(c2.len()))) } else { rest(&c2, from) };
        Out { text: Some(c2.into_iter().collect()), cursor, save: false }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keys typed in order from `at` in `text`: the text and cursor after.
    fn run(text: &str, at: usize, keys: &str) -> (String, usize, Vim) {
        let mut v = Vim::default();
        let (mut t, mut c) = (text.to_owned(), at);
        for ch in keys.chars() {
            let k = match ch {
                '⎋' => Key::Esc,
                '⏎' => Key::Enter,
                '®' => Key::Redo,
                ch => Key::Char(ch),
            };
            if v.mode == Mode::Insert && k != Key::Esc {
                // The editor itself types in insert mode.
                let mut cs: Vec<char> = t.chars().collect();
                cs.insert(c, ch);
                t = cs.into_iter().collect();
                c += 1;
                continue;
            }
            let o = v.key(&t, c, k);
            if let Some(n) = o.text {
                t = n;
            }
            c = o.cursor;
        }
        (t, c, v)
    }

    #[test]
    fn motions() {
        let t = "alpha beta_gamma, delta\nsecond line\n  third";
        assert_eq!(run(t, 0, "w").1, 6);
        assert_eq!(run(t, 0, "2w").1, 16);
        assert_eq!(run(t, 6, "e").1, 15);
        assert_eq!(run(t, 16, "b").1, 6);
        assert_eq!(run(t, 3, "$").1, 22);
        assert_eq!(run(t, 3, "j").1, 27);
        assert_eq!(run(t, 30, "k").1, 6);
        assert_eq!(run(t, 3, "G").1, 38);
        assert_eq!(run(t, 40, "gg").1, 0);
        assert_eq!(run(t, 0, "2G").1, 24);
        assert_eq!(run(t, 0, ":3⏎").1, 38);
        assert_eq!(run(t, 40, "0").1, 36);
        assert_eq!(run(t, 40, "^").1, 38);
        // Never on the newline at a line's end.
        assert_eq!(run("ab\ncd", 0, "5l").1, 1);
    }

    #[test]
    fn edits_and_undo() {
        assert_eq!(run("one two three", 0, "dw").0, "two three");
        assert_eq!(run("one two three", 4, "cwTWO⎋").0, "one TWO three");
        assert_eq!(run("a\nb\nc", 2, "dd").0, "a\nc");
        assert_eq!(run("a\nb\nc", 4, "dd").0, "a\nb");
        assert_eq!(run("a\nb\nc", 0, "2dd").0, "c");
        assert_eq!(run("a\nb\nc", 0, "yyp").0, "a\na\nb\nc");
        assert_eq!(run("a\nb\nc", 4, "yyP").0, "a\nb\nc\nc");
        assert_eq!(run("abc", 0, "xp").0, "bac");
        assert_eq!(run("abc def", 0, "D").0, "");
        assert_eq!(run("abc", 1, "rX").0, "aXc");
        assert_eq!(run("a\n  b", 0, "J").0, "a b");
        assert_eq!(run("  x", 2, "oy⎋").0, "  x\n  y");
        assert_eq!(run("x", 0, "Oy⎋").0, "y\nx");
        assert_eq!(run("abc", 0, "Ad⎋").0, "abcd");
        let (t, _, _) = run("one two", 0, "dwu");
        assert_eq!(t, "one two");
        assert_eq!(run("one two", 0, "dwu®").0, "two");
        // One undo takes back everything typed in one insert.
        assert_eq!(run("x", 0, "ahello⎋u").0, "x");
    }

    #[test]
    fn visual_and_commands() {
        assert_eq!(run("hello world", 0, "vlld").0, "lo world");
        assert_eq!(run("a\nb\nc", 0, "Vjd").0, "c");
        assert_eq!(run("a\nb", 0, "V>").0, "    a\nb");
        assert_eq!(run("hello", 0, "vly$p").0, "hellohe");
        let mut v = Vim::default();
        for ch in ":w".chars() {
            v.key("x", 0, Key::Char(ch));
        }
        assert!(v.key("x", 0, Key::Enter).save);
        assert!(v.cmd.is_none());
    }

    #[test]
    fn the_drawn_cursor_and_the_mouse() {
        let t = "abc\n\nxy";
        let mut v = Vim::default();
        v.at = 1;
        assert_eq!(v.show(t), (1, 2));
        // Its own block read back: unchanged.
        v.follow(t, 1, 2);
        assert_eq!((v.at, v.mode), (1, Mode::Normal));
        // A click past a line's end rests on its last character.
        v.follow(t, 3, 3);
        assert_eq!(v.at, 2);
        // An empty line draws no block.
        v.at = 4;
        assert_eq!(v.show(t), (4, 4));
        // A drag selects: visual, the cursor on the last character taken.
        v.follow(t, 5, 7);
        assert_eq!((v.mode, v.anchor, v.at), (Mode::Visual, 5, 6));
        assert_eq!(v.show(t), (5, 7));
    }

    #[test]
    fn esc_leaves_insert_one_back() {
        let (_, c, v) = run("abc", 0, "A⎋");
        assert_eq!((c, v.mode), (2, Mode::Normal));
    }
}

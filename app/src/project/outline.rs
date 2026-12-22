//! What a source file defines and what each definition calls: the Tree tab
//! opens a file into its functions, and a function into its calls (operator,
//! 2026-12-21: "tree should expand down into function calls in the files for
//! supported languages").
//!
//! No parser per language and no language server: a file's strings and
//! comments are blanked first (`mask`, same length, newlines kept), so what
//! is left is code, and a few patterns per language find definitions in it.
//! A definition's extent is its braces (R, Rust, JS/TS, Go, shell), its
//! indentation (Python) or its `end` (Julia). A call is a name followed by
//! `(` (`name!(` for a Rust macro); in the shell, the word in command
//! position. Each call belongs to the innermost definition around it, or to
//! the file's top level.
//!
//! Approximate on purpose: it is a map to walk, and every row opens the
//! file at its line, so a miss costs a scroll, never a wrong edit.

use regex_lite::Regex;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    R,
    Python,
    Rust,
    Js,
    Go,
    Julia,
    Shell,
}

/// The languages Tree opens into functions, by file name.
pub fn lang_of(path: &str) -> Option<Lang> {
    let name = path.rsplit('/').next().unwrap_or(path);
    let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase())?;
    Some(match ext.as_str() {
        "r" => Lang::R,
        "py" | "pyw" => Lang::Python,
        "rs" => Lang::Rust,
        "js" | "mjs" | "cjs" | "jsx" | "ts" | "mts" | "cts" | "tsx" => Lang::Js,
        "go" => Lang::Go,
        "jl" => Lang::Julia,
        "sh" | "bash" | "zsh" => Lang::Shell,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Function,
    /// What holds functions: a class, an impl, a trait, a module.
    Holder,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub name: String,
    /// The first call's line, from 1.
    pub line: usize,
    pub count: usize,
}

#[derive(Clone, Debug)]
pub struct Def {
    pub name: String,
    pub kind: Kind,
    /// Its first and last lines, from 1.
    pub line: usize,
    pub end: usize,
    /// The definition it sits in, as an index into `Outline::defs`.
    pub parent: Option<usize>,
    /// What it calls itself, in first-call order: not what the
    /// definitions inside it call.
    pub calls: Vec<Call>,
}

#[derive(Clone, Debug, Default)]
pub struct Outline {
    /// In file order.
    pub defs: Vec<Def>,
    /// Calls made outside every definition: a script's own steps.
    pub top: Vec<Call>,
}

impl Outline {
    /// The definitions directly inside `parent` (None: the file's top).
    pub fn children(&self, parent: Option<usize>) -> impl Iterator<Item = (usize, &Def)> {
        self.defs.iter().enumerate().filter(move |(_, d)| d.parent == parent)
    }

    pub fn calls_of(&self, parent: Option<usize>) -> &[Call] {
        match parent {
            Some(i) => &self.defs[i].calls,
            None => &self.top,
        }
    }

    /// Whether `parent` has anything to show under it.
    pub fn has_children(&self, parent: Option<usize>) -> bool {
        !self.calls_of(parent).is_empty() || self.children(parent).next().is_some()
    }

    /// The definition in this file a call reaches: by its whole name, else
    /// by its last part (`self.open` reaches `open`, `Foo::new` reaches
    /// `new`). The first one wins when two share a name.
    pub fn callee(&self, call: &str) -> Option<usize> {
        let fns = || self.defs.iter().enumerate().filter(|(_, d)| d.kind == Kind::Function);
        if let Some((i, _)) = fns().find(|(_, d)| d.name == call) {
            return Some(i);
        }
        let last = call.rsplit(|c| c == '.' || c == '$' || c == ':').next().unwrap_or(call);
        (last != call).then(|| fns().find(|(_, d)| d.name == last).map(|(i, _)| i)).flatten()
    }
}

/// The outline of `text`, written in `lang`.
pub fn outline(text: &str, lang: Lang) -> Outline {
    let m = mask(text, lang);
    let b = m.as_bytes();
    let starts = line_starts(b);
    let line = |at: usize| starts.partition_point(|&s| s <= at);

    // (start, body end, name, name's offset, kind)
    let mut found: Vec<(usize, usize, String, usize, Kind)> = Vec::new();
    // regex-lite tries every byte (110 ms a pattern over Cove's 7,000-line
    // ide.rs), so a pattern runs only on lines holding one of its words.
    let pats = def_patterns(lang);
    let mut at = 0;
    for ln in m.split_inclusive('\n') {
        let off = at;
        at += ln.len();
        for (re, kind, words) in &pats {
            if !words.iter().any(|w| ln.contains(w)) {
                continue;
            }
            let Some(c) = re.captures(ln) else { continue };
            let kind = *kind;
            let whole = c.get(0).unwrap();
            let Some(n) = c.name("n") else { continue };
            // `if (x) {` has a method's shape in JS.
            if keyword(lang, n.as_str()) {
                continue;
            }
            let start = off + whole.start() + (whole.as_str().len() - whole.as_str().trim_start().len());
            let wend = off + whole.end();
            let end = match lang {
                Lang::Python => py_end(b, start),
                Lang::Julia if c.name("short").is_some() => line_end(b, wend),
                Lang::Julia => julia_end(b, start),
                Lang::R | Lang::Js => body_end(b, wend, true),
                _ => body_end(b, wend, false),
            };
            let name = n.as_str().split_whitespace().collect::<Vec<_>>().join(" ");
            if !found.iter().any(|f| f.0 == start) {
                found.push((start, end.max(start), name, off + n.start(), kind));
            }
        }
    }
    found.sort_by_key(|f| (f.0, std::cmp::Reverse(f.1)));

    let mut defs: Vec<Def> = Vec::with_capacity(found.len());
    for (k, f) in found.iter().enumerate() {
        // The innermost earlier definition whose body holds this one.
        let parent = (0..k).rev().find(|&j| found[j].0 < f.0 && f.0 <= found[j].1);
        defs.push(Def { name: f.2.clone(), kind: f.4, line: line(f.0), end: line(f.1), parent, calls: Vec::new() });
    }
    let names_at: Vec<usize> = found.iter().map(|f| f.3).collect();

    let mut top: Vec<Call> = Vec::new();
    for (name, at) in calls(&m, lang) {
        if names_at.contains(&at) {
            continue;
        }
        let owner = found.iter().enumerate().rev().find(|(_, f)| f.0 <= at && at <= f.1).map(|(i, _)| i);
        let list = match owner {
            Some(i) => &mut defs[i].calls,
            None => &mut top,
        };
        match list.iter_mut().find(|c| c.name == name) {
            Some(c) => c.count += 1,
            None => list.push(Call { name, line: line(at), count: 1 }),
        }
    }
    Outline { defs, top }
}

fn line_starts(b: &[u8]) -> Vec<usize> {
    let mut v = vec![0];
    v.extend(b.iter().enumerate().filter(|(_, &c)| c == b'\n').map(|(i, _)| i + 1));
    v
}

fn line_end(b: &[u8], from: usize) -> usize {
    b[from.min(b.len())..].iter().position(|&c| c == b'\n').map_or(b.len(), |p| from + p)
}

fn def_patterns(lang: Lang) -> Vec<(Regex, Kind, &'static [&'static str])> {
    let re = |s: &str| Regex::new(s).expect("outline pattern");
    use Kind::{Function as F, Holder as H};
    match lang {
        Lang::R => vec![(re(r"(?m)^[ \t]*(?P<n>[A-Za-z.][\w.]*|`[^`\n]+`)[ \t]*(?:<<?-|=)[ \t]*(?:function\b|\\)"), F, &["function", "\\"])],
        Lang::Python => vec![
            (re(r"(?m)^[ \t]*(?:async[ \t]+)?def[ \t]+(?P<n>\w+)"), F, &["def"]),
            (re(r"(?m)^[ \t]*class[ \t]+(?P<n>\w+)"), H, &["class"]),
        ],
        Lang::Rust => vec![
            (re(r"(?m)^[ \t]*(?:pub(?:\([^)\n]*\))?[ \t]+)?(?:(?:const|async|unsafe|extern)[ \t]+)*fn[ \t]+(?P<n>\w+)"), F, &["fn"]),
            (re(r"(?m)^[ \t]*(?P<n>(?:unsafe[ \t]+)?impl\b[^{;\n]*)"), H, &["impl"]),
            (re(r"(?m)^[ \t]*(?:pub(?:\([^)\n]*\))?[ \t]+)?(?:unsafe[ \t]+)?(?P<n>(?:trait|mod)[ \t]+\w+)[^;\n]*\{"), H, &["trait", "mod"]),
        ],
        Lang::Js => vec![
            (re(r"(?m)^[ \t]*(?:export[ \t]+)?(?:default[ \t]+)?(?:async[ \t]+)?function\*?[ \t]*(?P<n>[\w$]+)"), F, &["function"]),
            (re(r"(?m)^[ \t]*(?:export[ \t]+)?(?:const|let|var)[ \t]+(?P<n>[\w$]+)[ \t]*(?::[^=\n]+)?=[ \t]*(?:async[ \t]+)?(?:function\b|\([^)\n]*\)[ \t]*(?::[^=\n]+)?=>|[\w$]+[ \t]*=>)"), F, &["=>", "function"]),
            (re(r"(?m)^[ \t]*(?:export[ \t]+)?(?:default[ \t]+)?(?:abstract[ \t]+)?class[ \t]+(?P<n>[\w$]+)"), H, &["class"]),
            (re(r"(?m)^[ \t]+(?:(?:static|async|get|set|public|private|protected|override|readonly)[ \t]+)*(?P<n>[A-Za-z_$][\w$]*)[ \t]*\([^)\n]*\)[ \t]*(?::[^{\n]+)?\{"), F, &["{"]),
        ],
        Lang::Go => vec![(re(r"(?m)^func[ \t]*(?:\([^)\n]*\)[ \t]*)?(?P<n>\w+)"), F, &["func"])],
        Lang::Julia => vec![
            (re(r"(?m)^[ \t]*(?:function|macro)[ \t]+(?P<n>[\w.!]+)"), F, &["function", "macro"]),
            (re(r"(?m)^[ \t]*(?P<short>)(?P<n>[\w.!]+)\([^)\n]*\)[ \t]*(?:where[^=\n]*)?=[^=>]"), F, &["="]),
            (re(r"(?m)^[ \t]*(?:mutable[ \t]+)?(?:module|struct)[ \t]+(?P<n>\w+)"), H, &["module", "struct"]),
        ],
        Lang::Shell => vec![
            (re(r"(?m)^[ \t]*(?:function[ \t]+)?(?P<n>[A-Za-z_][\w:.-]*)[ \t]*\(\)"), F, &["()"]),
            (re(r"(?m)^[ \t]*function[ \t]+(?P<n>[A-Za-z_][\w:.-]*)[ \t]*\{"), F, &["function"]),
        ],
    }
}

/// Words followed by `(` that are the language, not a call.
fn keyword(lang: Lang, w: &str) -> bool {
    const ALL: &[&str] = &["if", "for", "while", "switch", "return", "function", "fn", "match", "catch", "in", "not", "and", "or", "elif", "else", "do", "case"];
    let own: &[&str] = match lang {
        Lang::R => &["repeat"],
        Lang::Python => &["def", "class", "lambda", "with", "assert", "del", "yield", "await", "is", "except", "print_function"],
        Lang::Rust => &["Some", "Ok", "Err", "loop", "impl", "where", "as", "move", "unsafe", "dyn", "pub", "let", "mut", "ref", "box"],
        Lang::Js => &["typeof", "new", "async", "await", "yield", "delete", "void", "super", "import", "sizeof", "constructor"],
        Lang::Go => &["func", "go", "defer", "select", "range", "chan", "map", "struct", "interface"],
        Lang::Julia => &["end", "begin", "let", "try", "macro", "quote", "where", "isa"],
        Lang::Shell => &[],
    };
    ALL.contains(&w) || own.contains(&w)
}

/// Every call in the masked text: its name and where the name starts.
fn calls(m: &str, lang: Lang) -> Vec<(String, usize)> {
    if lang == Lang::Shell {
        return shell_commands(m);
    }
    // A hand scan, not a regex: regex-lite took 130 ms over ide.rs.
    let b = m.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut out = Vec::new();
    let mut i = 0;
    while i < b.len() {
        if !word(b[i]) {
            i += 1;
            continue;
        }
        let s = i;
        while i < b.len() && word(b[i]) {
            i += 1;
        }
        if b[s].is_ascii_digit() || (s > 0 && b[s - 1] == b'\'') {
            continue; // a number, or a Rust lifetime
        }
        // The chain: a::b, a.b, a$b, a@b.
        loop {
            let sep = if b[i..].starts_with(b"::") { 2 } else if i < b.len() && matches!(b[i], b'.' | b'$' | b'@') { 1 } else { 0 };
            if sep == 0 || i + sep >= b.len() || !(b[i + sep].is_ascii_alphabetic() || b[i + sep] == b'_') {
                break;
            }
            i += sep;
            while i < b.len() && word(b[i]) {
                i += 1;
            }
        }
        let e = i;
        let bang = i < b.len() && b[i] == b'!';
        let mut j = i + usize::from(bang);
        while j < b.len() && (b[j] == b' ' || b[j] == b'\t') {
            j += 1;
        }
        if j >= b.len() || b[j] != b'(' {
            continue;
        }
        let mut name = m[s..e].to_owned();
        if keyword(lang, &name) {
            continue;
        }
        // R names may start with a dot (`.helper()`); elsewhere a dot
        // before the name is a method on what came before.
        if lang == Lang::R && s > 0 && b[s - 1] == b'.' {
            name.insert(0, '.');
        }
        if bang {
            match lang {
                Lang::Rust | Lang::Julia => name.push('!'),
                _ => continue,
            }
        }
        out.push((name, s));
    }
    out
}

/// The shell's calls: the first word of each command.
fn shell_commands(m: &str) -> Vec<(String, usize)> {
    const SKIP: &[&str] = &["if", "then", "else", "elif", "fi", "for", "while", "until", "do", "done", "case", "esac", "in", "function", "return", "local", "export", "declare", "readonly", "set", "shift", "exit", "true", "false", "break", "continue", "time", "!", "{", "}", "[[", "]]", "["];
    let re = Regex::new(r"(?m)(?:^|[|;&(`]|\$\(|\{[ \t]|\bthen\b|\bdo\b|\belse\b)[ \t]*(?P<n>[A-Za-z_][\w.:-]*)").unwrap();
    let b = m.as_bytes();
    let mut out = Vec::new();
    for c in re.captures_iter(m) {
        let n = c.name("n").unwrap();
        let after = b.get(n.end()).copied();
        // An assignment (`x=1`) or a definition (`f()`), not a command.
        if matches!(after, Some(b'=') | Some(b'(')) || SKIP.contains(&n.as_str()) {
            continue;
        }
        out.push((n.as_str().to_owned(), n.start()));
    }
    out
}

/// Where a body starting at or after `from` ends: its matching `}`, or the
/// end of a statement with no braces (`;`, or the line's end when
/// `line_ends` - R's `f <- function(x) x + 1`).
fn body_end(b: &[u8], from: usize, line_ends: bool) -> usize {
    let (mut depth, mut i, mut seen) = (0i32, from, false);
    while i < b.len() {
        match b[i] {
            b'(' | b'[' => depth += 1,
            b')' | b']' => depth -= 1,
            b'{' if depth <= 0 => return match_brace(b, i),
            b';' if depth <= 0 => return i,
            b'\n' if depth <= 0 && line_ends && seen => {
                // `function(x)` with its `{` on the next line.
                let j = i + b[i..].iter().position(|c| !c.is_ascii_whitespace()).unwrap_or(b.len() - i);
                if j < b.len() && b[j] == b'{' {
                    return match_brace(b, j);
                }
                return i;
            }
            _ => {}
        }
        seen |= !b[i].is_ascii_whitespace();
        i += 1;
    }
    b.len()
}

fn match_brace(b: &[u8], open: usize) -> usize {
    let mut depth = 0i32;
    for (i, &c) in b.iter().enumerate().skip(open) {
        match c {
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return i;
                }
            }
            _ => {}
        }
    }
    b.len()
}

fn indent(line: &[u8]) -> usize {
    line.iter().take_while(|c| **c == b' ' || **c == b'\t').count()
}

/// A Python block's end: past its header's `:`, the last line indented
/// deeper than the header.
fn py_end(b: &[u8], start: usize) -> usize {
    let ls = start - b[..start].iter().rev().take_while(|&&c| c != b'\n').count();
    let own = indent(&b[ls..]);
    let mut depth = 0i32;
    let mut i = start;
    while i < b.len() {
        match b[i] {
            b'(' | b'[' | b'{' => depth += 1,
            b')' | b']' | b'}' => depth -= 1,
            b':' if depth <= 0 => break,
            _ => {}
        }
        i += 1;
    }
    let mut end = line_end(b, i);
    let mut at = end + 1;
    while at < b.len() {
        let le = line_end(b, at);
        let l = &b[at..le];
        if l.iter().any(|c| !c.is_ascii_whitespace()) {
            if indent(l) <= own {
                break;
            }
            end = le;
        }
        at = le + 1;
    }
    end
}

/// A Julia block's `end`, counting the blocks opened inside it; `end`
/// inside brackets is an index (`x[end]`).
fn julia_end(b: &[u8], start: usize) -> usize {
    const OPEN: &[&[u8]] = &[b"function", b"macro", b"if", b"for", b"while", b"begin", b"let", b"do", b"try", b"struct", b"module", b"baremodule", b"quote", b"abstract", b"primitive"];
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_' || c == b'!';
    let (mut blocks, mut brackets, mut i) = (0i32, 0i32, start);
    while i < b.len() {
        let c = b[i];
        if c == b'[' || c == b'(' {
            brackets += 1;
        } else if c == b']' || c == b')' {
            brackets -= 1;
        } else if word(c) && (i == 0 || !word(b[i - 1])) {
            let s = i;
            while i < b.len() && word(b[i]) {
                i += 1;
            }
            let w = &b[s..i];
            if brackets <= 0 && w == b"end" {
                blocks -= 1;
                if blocks <= 0 {
                    return i;
                }
            } else if brackets <= 0 && OPEN.contains(&w) {
                blocks += 1;
            }
            continue;
        }
        i += 1;
    }
    b.len()
}

/// `text` with its strings and comments turned to spaces: the same length,
/// every newline kept, so offsets and lines still match the file.
pub fn mask(text: &str, lang: Lang) -> String {
    let b = text.as_bytes();
    let mut out = b.to_vec();
    let blank = |out: &mut Vec<u8>, from: usize, to: usize| {
        for c in &mut out[from..to.min(b.len())] {
            if *c != b'\n' {
                *c = b' ';
            }
        }
    };
    let hash = matches!(lang, Lang::R | Lang::Python | Lang::Julia | Lang::Shell);
    let slash = matches!(lang, Lang::Rust | Lang::Js | Lang::Go);
    let mut i = 0;
    while i < b.len() {
        let c = b[i];
        let prev = if i > 0 { b[i - 1] } else { b'\n' };
        let rest = &b[i..];
        // Comments.
        if lang == Lang::Julia && rest.starts_with(b"#=") {
            let end = find(b, i + 2, b"=#").map_or(b.len(), |e| e + 2);
            blank(&mut out, i, end);
            i = end;
            continue;
        }
        if hash && c == b'#' && (lang != Lang::Shell || prev.is_ascii_whitespace() || prev == b';') {
            let end = line_end(b, i);
            blank(&mut out, i, end);
            i = end;
            continue;
        }
        if slash && rest.starts_with(b"//") {
            let end = line_end(b, i);
            blank(&mut out, i, end);
            i = end;
            continue;
        }
        if slash && rest.starts_with(b"/*") {
            let end = find(b, i + 2, b"*/").map_or(b.len(), |e| e + 2);
            blank(&mut out, i, end);
            i = end;
            continue;
        }
        // Strings.
        if matches!(lang, Lang::Python | Lang::Julia) && (rest.starts_with(b"\"\"\"") || (lang == Lang::Python && rest.starts_with(b"'''"))) {
            let q = &rest[..3];
            let end = find(b, i + 3, q).map_or(b.len(), |e| e + 3);
            blank(&mut out, i, end);
            i = end;
            continue;
        }
        if lang == Lang::Rust && (c == b'r' || c == b'b') && !(prev.is_ascii_alphanumeric() || prev == b'_') {
            // r"..", r#".."#, br#".."#.
            let mut j = i + 1;
            if c == b'b' && b.get(j) == Some(&b'r') {
                j += 1;
            }
            if c == b'r' || j > i + 1 {
                let hashes = b[j..].iter().take_while(|&&h| h == b'#').count();
                if b.get(j + hashes) == Some(&b'"') {
                    let mut close = b"\"".to_vec();
                    close.extend(std::iter::repeat(b'#').take(hashes));
                    let end = find(b, j + hashes + 1, &close).map_or(b.len(), |e| e + close.len());
                    blank(&mut out, i, end);
                    i = end;
                    continue;
                }
            }
        }
        let quote = match c {
            b'"' => true,
            b'\'' => match lang {
                // A char literal ('x', '\n'), never a lifetime or a transpose.
                Lang::Rust | Lang::Julia => {
                    let transpose = lang == Lang::Julia && (prev.is_ascii_alphanumeric() || matches!(prev, b'_' | b')' | b']' | b'\''));
                    !transpose && (rest.get(1) == Some(&b'\\') || char_then_quote(rest))
                }
                Lang::Go => true,
                _ => true,
            },
            b'`' => matches!(lang, Lang::Js | Lang::Go | Lang::Shell),
            _ => false,
        };
        if quote {
            let escapes = !(lang == Lang::Shell && c == b'\'') && !(lang == Lang::Go && c == b'`');
            let multiline = c == b'`' || lang == Lang::Shell || lang == Lang::R || lang == Lang::Rust || lang == Lang::Julia;
            let mut j = i + 1;
            while j < b.len() {
                if escapes && b[j] == b'\\' {
                    j += 2;
                    continue;
                }
                if b[j] == c || (b[j] == b'\n' && !multiline) {
                    break;
                }
                j += 1;
            }
            let end = (j + 1).min(b.len());
            blank(&mut out, i, end);
            i = end;
            continue;
        }
        i += 1;
    }
    // Only ASCII bytes were written, over whole characters' bytes.
    String::from_utf8(out).unwrap_or_else(|e| String::from_utf8_lossy(e.as_bytes()).into_owned())
}

fn find(b: &[u8], from: usize, pat: &[u8]) -> Option<usize> {
    if from >= b.len() {
        return None;
    }
    b[from..].windows(pat.len()).position(|w| w == pat).map(|p| from + p)
}

/// `'x'`: one character (of any width) and a closing quote.
fn char_then_quote(rest: &[u8]) -> bool {
    let s = std::str::from_utf8(&rest[1..rest.len().min(6)]).unwrap_or_else(|e| std::str::from_utf8(&rest[1..1 + e.valid_up_to()]).unwrap_or(""));
    let mut cs = s.chars();
    matches!((cs.next(), cs.next()), (Some(_), Some('\'')))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(o: &Outline, parent: Option<usize>) -> Vec<String> {
        o.children(parent).map(|(_, d)| d.name.clone()).collect()
    }
    fn called(o: &Outline, parent: Option<usize>) -> Vec<String> {
        o.calls_of(parent).iter().map(|c| c.name.clone()).collect()
    }

    #[test]
    fn r_functions_and_their_calls() {
        let src = ".hid <- function() 1\nbox::use(shiny)\n.hid()\n# helper(x) in a comment\nhelper <- function(x) {\n  y <- paste0(\"a(\", x)\n  is.null(y)\n  inner <- function() stop('no')\n  inner()\n}\nui <- function(id)\n{\n  helper(id); helper(2)\n}\nadd <- \\(a) a + sum(1)\nui('x')\n";
        let o = outline(src, Lang::R);
        assert_eq!(names(&o, None), [".hid", "helper", "ui", "add"]);
        let h = o.defs.iter().position(|d| d.name == "helper").unwrap();
        assert_eq!(called(&o, Some(h)), ["paste0", "is.null", "inner"]);
        assert_eq!(names(&o, Some(h)), ["inner"]);
        let inner = o.defs.iter().position(|d| d.name == "inner").unwrap();
        assert_eq!(called(&o, Some(inner)), ["stop"]);
        let ui = o.defs.iter().position(|d| d.name == "ui").unwrap();
        assert_eq!((o.defs[ui].line, o.defs[ui].end), (11, 14));
        assert_eq!(o.defs[ui].calls[0], Call { name: "helper".into(), line: 13, count: 2 });
        assert_eq!(called(&o, Some(o.defs.iter().position(|d| d.name == "add").unwrap())), ["sum"]);
        assert_eq!(called(&o, None), ["box::use", ".hid", "ui"]);
        assert_eq!(o.callee("helper"), Some(h));
    }

    #[test]
    fn python_by_indentation() {
        let src = "import os\n\nclass App:\n    def run(self, x):\n        \"\"\"run(it) here\"\"\"\n        self.load(x)\n\n        return len(x)\n\n    def load(self, p):\n        os.path.join(p, 'a(')\n\nApp().run(1)\n";
        let o = outline(src, Lang::Python);
        assert_eq!(names(&o, None), ["App"]);
        assert_eq!(names(&o, Some(0)), ["run", "load"]);
        assert_eq!(called(&o, Some(1)), ["self.load", "len"]);
        assert_eq!((o.defs[1].line, o.defs[1].end), (4, 8));
        assert_eq!(called(&o, Some(2)), ["os.path.join"]);
        assert_eq!(called(&o, None), ["App", "run"]);
        assert_eq!(o.callee("self.load"), Some(2));
    }

    #[test]
    fn rust_impls_hold_methods_and_strings_hide_calls() {
        let src = "impl<'a> Foo<'a> {\n    pub fn new() -> Self {\n        let c = 'x';\n        let s = r#\"fake(\"#;\n        Self::build(format!(\"{}\", c))\n    }\n    fn build(s: String) -> Self where Self: Sized\n    {\n        Some(s).unwrap()\n    }\n}\nfn main() { Foo::new(); }\n";
        let o = outline(src, Lang::Rust);
        assert_eq!(names(&o, None), ["impl<'a> Foo<'a>", "main"]);
        assert_eq!(names(&o, Some(0)), ["new", "build"]);
        assert_eq!(called(&o, Some(1)), ["Self::build", "format!"]);
        assert_eq!(called(&o, Some(2)), ["unwrap"]);
        assert_eq!(o.defs[2].end, 10);
        assert_eq!(o.callee("Foo::new"), Some(1));
    }

    #[test]
    fn js_shell_julia_go() {
        let js = "export function a() { b(); }\nconst b = async (x) => {\n  return fetch(`u(${x})`);\n};\nclass K {\n  m(y) {\n    if (y) a();\n  }\n}\n";
        let o = outline(js, Lang::Js);
        assert_eq!(names(&o, None), ["a", "b", "K"]);
        assert_eq!(called(&o, Some(1)), ["fetch"]);
        assert_eq!(called(&o, Some(3)), ["a"]);

        let sh = "#!/bin/bash\nbuild() {\n  log \"go\" && make -j4 | tee x\n}\nlog() { echo \"$1\"; }\nbuild\n";
        let o = outline(sh, Lang::Shell);
        assert_eq!(names(&o, None), ["build", "log"]);
        assert_eq!(called(&o, Some(0)), ["log", "make", "tee"]);
        assert_eq!(called(&o, Some(1)), ["echo"]);
        assert_eq!(called(&o, None), ["build"]);

        let jl = "function f(x)\n  for i in 1:2\n    g(x[end])\n  end\n  push!(x, 1)\nend\ng(y) = sum(y)'\n";
        let o = outline(jl, Lang::Julia);
        assert_eq!(names(&o, None), ["f", "g"]);
        assert_eq!(o.defs[0].end, 6);
        assert_eq!(called(&o, Some(0)), ["g", "push!"]);
        assert_eq!(called(&o, Some(1)), ["sum"]);

        let go = "func (s *S) Run(ctx context.Context) error {\n\treturn s.step(ctx)\n}\n";
        let o = outline(go, Lang::Go);
        assert_eq!(names(&o, None), ["Run"]);
        assert_eq!(called(&o, Some(0)), ["s.step"]);
        assert_eq!(lang_of("a/b/app.R"), Some(Lang::R));
        assert_eq!(lang_of("README.md"), None);
    }
}

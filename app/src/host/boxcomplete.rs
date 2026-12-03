//! Completion that knows `box::use` (operator, 2026-11-18: "file completion
//! in cove is not box:: aware and should be"). After `alias$` in an R file,
//! where the file says `box::use(alias = ...)`, `box::use(shiny)` or
//! `box::use(r / app)`, the list is what that module exports:
//!
//! - a local module (`r / app`, `./x`, `../y`): the names its file marks
//!   `#' @export`, found the way box finds it - beside the file, then up its
//!   folders (box.path is the project's root in every starter);
//! - a package (`shiny`, `dplyr`): the `export(...)` lines of its NAMESPACE,
//!   in the R libraries of the project's environment.
//!
//! Neither needs R running: R's own completion cannot see into an alias it
//! never attached, and a busy R answers nothing at all (the operator's
//! screenshot: `shiny$shinyA` offered only the file's own words).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;

use crate::api::{Completion, Intel};

/// What `alias` names in `box::use(...)`.
#[derive(Debug, Clone, PartialEq)]
enum Target {
    Package(String),
    /// Path segments, as written: ["r", "app"], [".", "x"], ["..", "y"].
    Module(Vec<String>),
}

/// The completion for `alias$partial` at the cursor, when alias comes from
/// a box::use in `text` and its names can be read.
pub fn complete(path: &str, text: &str, line: &str, col: usize, row: usize, env: &str) -> Option<Completion> {
    let before: String = line.chars().take(col).collect();
    // Inside a call to a function this file or a box module defines: its
    // arguments not given yet, each with its @param (RStudio's and VS Code's
    // argument hints). The whole text up to the cursor, so a call spread over
    // lines (Sys.setenv(\n  A = 1,\n  B…) is still seen as one.
    let upto: String = text.split('\n').take(row).map(|l| format!("{l}\n")).collect::<String>() + &before;
    if let Some(c) = complete_args(path, text, &upto, col) {
        return Some(c);
    }
    let (alias, partial) = dollar_word(&before)?;
    let target = uses(text).into_iter().find(|(a, _)| *a == alias)?.1;
    let (mut items, mut detail): (Vec<String>, Vec<String>) = match &target {
        Target::Module(segs) => {
            let file = find_module(Path::new(path), segs)?;
            let mut d: Vec<Def> = exported(&file).into_iter().filter(|d| d.name.starts_with(&partial)).collect();
            d.sort_by(|a, b| a.name.cmp(&b.name));
            d.dedup_by(|a, b| a.name == b.name);
            // Beside each name, how it is called and what it is for.
            d.iter().map(|d| (d.name.clone(), d.detail())).unzip()
        }
        Target::Package(p) => {
            let mut n: Vec<String> = package_exports(p, env)?.into_iter().filter(|n| n.starts_with(&partial)).collect();
            n.sort();
            n.dedup();
            let what = format!("{p} (box)");
            let k = n.len();
            (n, vec![what; k])
        }
    };
    items.truncate(400);
    detail.truncate(400);
    Some(Completion { start: col - partial.chars().count(), items, detail })
}

/// The names a box::use attaches (`r / log[log_info]`, `shiny[tags]`,
/// `[...]` for all) that begin with the word before the cursor: they are
/// called bare, so R's completion knows them only once attached in a session.
pub fn attached_words(path: &str, text: &str, line: &str, col: usize) -> Option<Completion> {
    let before: String = line.chars().take(col).collect();
    let partial: String = before.chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.').collect::<Vec<_>>().into_iter().rev().collect();
    let rest = &before[..before.len() - partial.len()];
    if partial.is_empty() || rest.ends_with('$') || rest.ends_with(':') || partial.starts_with(|c: char| c.is_ascii_digit()) {
        return None;
    }
    let mut out: Vec<(String, String)> = Vec::new();
    for (_, target, attach) in uses_full(text) {
        let defs = match &target {
            Target::Module(segs) => find_module(Path::new(path), segs).map(|f| exported(&f)).unwrap_or_default(),
            Target::Package(_) => Vec::new(),
        };
        for name in &attach {
            if name == "..." {
                out.extend(defs.iter().filter(|d| d.name.starts_with(&partial)).map(|d| (d.name.clone(), d.detail())));
            } else if name.starts_with(&partial) {
                let detail = match (&target, defs.iter().find(|d| d.name == *name)) {
                    (_, Some(d)) => d.detail(),
                    (Target::Package(p), None) => format!("{p} (box)"),
                    (Target::Module(s), None) => format!("{} (box module)", s.join("/")),
                };
                out.push((name.clone(), detail));
            }
        }
    }
    out.sort_by(|a, b| a.0.cmp(&b.0));
    out.dedup_by(|a, b| a.0 == b.0);
    if out.is_empty() {
        return None;
    }
    let (items, detail) = out.into_iter().unzip();
    Some(Completion { start: col - partial.chars().count(), items, detail })
}

/// What the editor shows and goes to for `word` - `alias$name`, a name a
/// box::use attaches, a module's alias, or a function this file defines at
/// its top level: the file and line it is defined on, its signature and its
/// roxygen title and @params (Query::RIntel; hover, F2 / F12 / Ctrl+click,
/// argument hints). None when this file and its box::use lines do not say.
pub fn resolve(path: &str, text: &str, word: &str) -> Option<Intel> {
    let word = word.trim().trim_matches('`');
    let file = Path::new(path);
    if let Some((alias, name)) = word.split_once('$') {
        let target = uses(text).into_iter().find(|(a, _)| a == alias)?.1;
        return match target {
            Target::Module(segs) => {
                let f = find_module(file, &segs)?;
                let text = std::fs::read_to_string(&f).ok()?;
                defs_in(&text).into_iter().find(|d| d.name == name).map(|d| d.intel(&f.to_string_lossy(), &segs.join("/")))
            }
            Target::Package(p) => Some(Intel { name: name.to_owned(), signature: format!("{p}::{name}"), from: p.clone(), ..Default::default() }),
        };
    }
    if let Some(d) = defs_in(text).into_iter().find(|d| d.name == word) {
        return Some(d.intel(path, "this file"));
    }
    for (alias, target, attach) in uses_full(text) {
        match &target {
            Target::Module(segs) => {
                let Some(f) = find_module(file, segs) else { continue };
                if alias == word {
                    let head = std::fs::read_to_string(&f).ok().map(|t| roxygen_title(&t)).unwrap_or_default();
                    return Some(Intel { path: f.to_string_lossy().into_owned(), line: 1, name: alias, signature: format!("box module {}", segs.join("/")), title: head, from: segs.join("/"), ..Default::default() });
                }
                if attach.iter().any(|a| a == word || a == "...") {
                    let t = std::fs::read_to_string(&f).ok()?;
                    if let Some(d) = defs_in(&t).into_iter().find(|d| d.name == word) {
                        return Some(d.intel(&f.to_string_lossy(), &segs.join("/")));
                    }
                }
            }
            Target::Package(p) if attach.iter().any(|a| a == word) => {
                return Some(Intel { name: word.to_owned(), signature: format!("{p}::{word}"), from: p.clone(), ..Default::default() });
            }
            Target::Package(_) => {}
        }
    }
    None
}

/// `name = ` for each argument of the call the cursor is in, not given yet,
/// that begins with what is typed.
fn complete_args(path: &str, text: &str, upto: &str, col: usize) -> Option<Completion> {
    let (callee, given, partial) = call_before(upto)?;
    let intel = resolve(path, text, &callee)?;
    if intel.params.is_empty() {
        return None;
    }
    let mut items = Vec::new();
    let mut detail = Vec::new();
    for (name, doc) in &intel.params {
        if name == "..." || given.iter().any(|g| g == name) || !name.starts_with(&partial) {
            continue;
        }
        items.push(format!("{name} = "));
        detail.push(if doc.is_empty() { format!("argument of {}", intel.name) } else { doc.clone() });
    }
    (!items.is_empty()).then(|| Completion { start: col - partial.chars().count(), items, detail })
}

/// The call the end of `upto` is inside: its callee (`app$ui_app`, `f`),
/// the argument names already given, and the bare word being typed as the
/// next argument. None outside a call, or where the argument being typed is
/// not a bare name (`x = 1`, `f(a + `).
pub fn call_before(upto: &str) -> Option<(String, Vec<String>, String)> {
    let chars: Vec<char> = upto.chars().collect();
    let (mut depth, mut open) = (0i32, None);
    let mut quote: Option<char> = None;
    // Back to the bracket the cursor is inside, strings skipped.
    let mut i = chars.len();
    while i > 0 {
        i -= 1;
        let c = chars[i];
        if let Some(q) = quote {
            if c == q && (i == 0 || chars[i - 1] != '\\') {
                quote = None;
            }
            continue;
        }
        match c {
            '"' | '\'' | '`' => quote = Some(c),
            ')' | ']' | '}' => depth += 1,
            '(' | '[' | '{' => {
                if depth == 0 {
                    if c == '(' {
                        open = Some(i);
                    }
                    break;
                }
                depth -= 1;
            }
            _ => {}
        }
    }
    let open = open?;
    let name_part = |c: char| c.is_alphanumeric() || c == '_' || c == '.' || c == '$';
    let mut a = open;
    while a > 0 && name_part(chars[a - 1]) {
        a -= 1;
    }
    let callee: String = chars[a..open].iter().collect();
    if callee.is_empty() || callee.starts_with(|c: char| c.is_ascii_digit() || c == '$') {
        return None;
    }
    // The arguments so far, at the call's own level.
    let inside: String = chars[open + 1..].iter().collect();
    let (mut parts, mut cur, mut d) = (Vec::new(), String::new(), 0i32);
    for c in inside.chars() {
        match c {
            '(' | '[' | '{' => d += 1,
            ')' | ']' | '}' => d -= 1,
            ',' if d == 0 => {
                parts.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    let given: Vec<String> = parts.iter().filter_map(|p| p.split_once('=').map(|(n, _)| n.trim().trim_matches('`').to_owned())).filter(|n| !n.is_empty() && !n.contains(char::is_whitespace)).collect();
    let partial = cur.trim_start().to_owned();
    if !partial.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '.') {
        return None;
    }
    Some((callee, given, partial))
}

/// A name a file assigns at its top level, as a reader wants it.
#[derive(Clone, Debug, Default, PartialEq)]
struct Def {
    name: String,
    /// The formals as written, `id, request`; None for a value, not a function.
    args: Option<String>,
    title: String,
    params: Vec<(String, String)>,
    /// 1-based.
    line: usize,
    exported: bool,
}

impl Def {
    fn signature(&self) -> String {
        match &self.args {
            Some(a) => format!("{}({a})", self.name),
            None => self.name.clone(),
        }
    }
    /// What the completion list shows beside the name.
    fn detail(&self) -> String {
        let sig = self.signature();
        if self.title.is_empty() {
            sig
        } else {
            format!("{sig} · {}", self.title)
        }
    }
    fn intel(&self, path: &str, from: &str) -> Intel {
        // Every formal named, @param doc or not.
        let mut params: Vec<(String, String)> = self.args.as_deref().map(formal_names).unwrap_or_default().into_iter().map(|n| {
            let doc = self.params.iter().find(|(p, _)| *p == n).map(|(_, d)| d.clone()).unwrap_or_default();
            (n, doc)
        }).collect();
        if params.is_empty() {
            params = self.params.clone();
        }
        Intel { path: path.to_owned(), line: self.line, name: self.name.clone(), signature: self.signature(), title: self.title.clone(), params, from: from.to_owned() }
    }
}

/// The names in a formals list: `id, request = NULL, ...` → id, request, ...
fn formal_names(args: &str) -> Vec<String> {
    let (mut out, mut cur, mut d) = (Vec::new(), String::new(), 0i32);
    for c in args.chars().chain(std::iter::once(',')) {
        match c {
            '(' | '[' | '{' => d += 1,
            ')' | ']' | '}' => d -= 1,
            ',' if d == 0 => {
                let n = cur.split('=').next().unwrap_or("").trim().trim_matches('`').to_owned();
                if !n.is_empty() {
                    out.push(n);
                }
                cur.clear();
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out
}

/// The first line of a file's opening roxygen block, if it has one.
fn roxygen_title(text: &str) -> String {
    text.lines().take_while(|l| l.trim_start().starts_with("#'") || l.trim().is_empty()).find_map(|l| {
        let t = l.trim_start().trim_start_matches("#'").trim();
        (!t.is_empty() && !t.starts_with('@')).then(|| t.to_owned())
    }).unwrap_or_default()
}

/// Every top-level assignment in `text`, with the roxygen block above it.
fn defs_in(text: &str) -> Vec<Def> {
    let lines: Vec<&str> = text.split('\n').collect();
    let mut out = Vec::new();
    let mut block: Vec<String> = Vec::new();
    let mut n = 0;
    while n < lines.len() {
        let l = lines[n];
        let t = l.trim();
        if let Some(r) = t.strip_prefix("#'") {
            block.push(r.trim().to_owned());
            n += 1;
            continue;
        }
        if t.is_empty() || t.starts_with('#') || l.starts_with([' ', '\t']) {
            if !t.is_empty() && !t.starts_with('#') {
                block.clear();
            }
            n += 1;
            continue;
        }
        let quoted = t.starts_with('`');
        let name: String = if quoted { t[1..].chars().take_while(|c| *c != '`').collect() } else { t.chars().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.').collect() };
        let used = if quoted { name.len() + 2 } else { name.len() };
        let rest = t.get(used..).unwrap_or("").trim_start();
        let after = rest.strip_prefix("<-").or_else(|| rest.strip_prefix("<<-")).or_else(|| rest.strip_prefix('=').filter(|r| !r.starts_with('=')));
        let Some(after) = after.filter(|_| !name.is_empty()) else {
            block.clear();
            n += 1;
            continue;
        };
        let after = after.trim_start();
        let is_fn = after.starts_with("function") && after["function".len()..].trim_start().starts_with('(') || after.starts_with("\\(");
        let args = is_fn.then(|| {
            // The formals, to their closing bracket, over as many lines as they take.
            let from: String = lines[n..].join("\n");
            let start = from.find('(').map(|i| i + 1).unwrap_or(0);
            let (mut d, mut end) = (1i32, from.len());
            for (k, c) in from[start..].char_indices() {
                match c {
                    '(' => d += 1,
                    ')' => {
                        d -= 1;
                        if d == 0 {
                            end = start + k;
                            break;
                        }
                    }
                    _ => {}
                }
            }
            from[start..end].lines().map(|x| x.split('#').next().unwrap_or("").trim()).filter(|x| !x.is_empty()).collect::<Vec<_>>().join(" ")
        });
        let exported = block.iter().any(|b| b.starts_with("@export"));
        let title = block.iter().find(|b| !b.is_empty() && !b.starts_with('@')).cloned().or_else(|| block.iter().find_map(|b| b.strip_prefix("@description").map(|d| d.trim().to_owned()).filter(|d| !d.is_empty()))).unwrap_or_default();
        let params = block.iter().filter_map(|b| b.strip_prefix("@param")).filter_map(|p| {
            let p = p.trim();
            let (name, doc) = p.split_once(char::is_whitespace).unwrap_or((p, ""));
            (!name.is_empty()).then(|| (name.to_owned(), doc.trim().to_owned()))
        }).collect();
        out.push(Def { name, args, title, params, line: n + 1, exported });
        block.clear();
        n += 1;
    }
    out
}

/// What a module file exports: the names marked `#' @export`, or every
/// top-level name when it marks none (box's rule).
fn exported(file: &Path) -> Vec<Def> {
    let Ok(text) = std::fs::read_to_string(file) else { return Vec::new() };
    let all = defs_in(&text);
    if all.iter().any(|d| d.exported) {
        all.into_iter().filter(|d| d.exported).collect()
    } else {
        all
    }
}

/// `alias$part` ending the text before the cursor.
fn dollar_word(before: &str) -> Option<(String, String)> {
    let part: String = before.chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.').collect::<Vec<_>>().into_iter().rev().collect();
    let rest = &before[..before.len() - part.len()];
    let rest = rest.strip_suffix('$')?;
    let alias: String = rest.chars().rev().take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '.').collect::<Vec<_>>().into_iter().rev().collect();
    (!alias.is_empty() && !alias.starts_with(|c: char| c.is_ascii_digit())).then_some((alias, part))
}

/// Every `box::use(...)` in the file, as (alias, what it names).
fn uses(text: &str) -> Vec<(String, Target)> {
    uses_full(text).into_iter().map(|(a, t, _)| (a, t)).collect()
}

/// The same, with each entry's attach list: `r / log[log_info]` → [log_info],
/// `[...]` → ["..."], `[a = b]` → [a].
fn uses_full(text: &str) -> Vec<(String, Target, Vec<String>)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(i) = text[from..].find("box::use(") {
        let start = from + i + "box::use(".len();
        // To the matching ")", across lines.
        let (mut depth, mut end) = (1i32, start);
        for (k, c) in text[start..].char_indices() {
            match c {
                '(' | '[' => depth += 1,
                ')' | ']' => {
                    depth -= 1;
                    if depth == 0 {
                        end = start + k;
                        break;
                    }
                }
                _ => {}
            }
        }
        if end <= start {
            break;
        }
        for entry in split_top(&text[start..end]) {
            if let Some((a, t)) = entry_target(&entry) {
                let attach = entry.split_once('[').map(|(_, r)| r.split(']').next().unwrap_or("")).map(|r| r.split(',').map(|x| clean(x.split('=').next().unwrap_or(""))).filter(|x| !x.is_empty()).collect()).unwrap_or_default();
                out.push((a, t, attach));
            }
        }
        from = end;
    }
    out
}

/// The entries of a box::use, split at its own commas (not those inside an
/// attach list `[a, b]` or a call).
fn split_top(s: &str) -> Vec<String> {
    let (mut out, mut cur, mut depth) = (Vec::new(), String::new(), 0i32);
    for c in s.chars() {
        match c {
            '(' | '[' => depth += 1,
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                out.push(std::mem::take(&mut cur));
                continue;
            }
            _ => {}
        }
        cur.push(c);
    }
    out.push(cur);
    out.into_iter().map(|e| e.lines().map(|l| l.split('#').next().unwrap_or("")).collect::<Vec<_>>().join(" ").trim().to_owned()).filter(|e| !e.is_empty()).collect()
}

fn entry_target(entry: &str) -> Option<(String, Target)> {
    // The attach list is not the module's name.
    let entry = entry.split('[').next().unwrap_or(entry).trim();
    let (alias, path) = match entry.split_once('=') {
        Some((a, p)) => (Some(clean(a)), p.trim()),
        None => (None, entry),
    };
    let segs: Vec<String> = path.split('/').map(clean).filter(|s| !s.is_empty()).collect();
    let last = segs.last()?.clone();
    let target = if segs.len() == 1 && !last.starts_with('.') { Target::Package(last.clone()) } else { Target::Module(segs) };
    Some((alias.unwrap_or(last), target))
}

fn clean(s: &str) -> String {
    s.trim().trim_matches('`').trim().to_owned()
}

/// The module's file, as box looks for it: `<segs>.R` (or `.r`, or the
/// folder's `__init__.R`), relative to the file for `.`/`..`, else from the
/// file's folder up.
fn find_module(file: &Path, segs: &[String]) -> Option<PathBuf> {
    let here = file.parent()?;
    let tries = |base: &Path| -> Option<PathBuf> {
        let mut p = base.to_path_buf();
        for s in segs {
            p.push(s);
        }
        [p.with_extension("R"), p.with_extension("r"), p.join("__init__.R"), p.join("__init__.r")].into_iter().find(|c| c.is_file())
    };
    if segs.first().is_some_and(|s| s == "." || s == "..") {
        return tries(here);
    }
    here.ancestors().take(8).find_map(tries)
}

/// A package's exports from its NAMESPACE, in the environment's libraries.
fn package_exports(pkg: &str, env: &str) -> Option<Vec<String>> {
    let libs = lib_paths(env)?;
    let ns = libs.iter().map(|l| l.join(pkg).join("NAMESPACE")).find(|p| p.is_file())?;
    let text = std::fs::read_to_string(ns).ok()?;
    Some(namespace_exports(&text))
}

fn namespace_exports(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for l in text.lines() {
        if let Some(inner) = l.trim().strip_prefix("export(").and_then(|r| r.strip_suffix(')')) {
            out.extend(inner.split(',').map(|n| n.trim().trim_matches('"').trim_matches('`').to_owned()).filter(|n| !n.is_empty()));
        }
    }
    out
}

/// The R libraries of `env` (its .libPaths()), asked of R once per
/// environment on a thread of its own (about 7 s), then kept. None until
/// then: the list falls back to R's own completion and the file's words.
fn lib_paths(env: &str) -> Option<Vec<PathBuf>> {
    static KNOWN: Mutex<Option<HashMap<String, Option<Vec<PathBuf>>>>> = Mutex::new(None);
    let mut known = KNOWN.lock().unwrap();
    let map = known.get_or_insert_with(HashMap::new);
    if let Some(v) = map.get(env) {
        return v.clone();
    }
    map.insert(env.to_owned(), None);
    let env = env.to_owned();
    std::thread::spawn(move || {
        let prefix = crate::host::kernel::module_prefix(&env).unwrap_or_default();
        let out = crate::host::runner::capture_within(&format!("{prefix}Rscript -e 'cat(.libPaths(), sep=\"\\n\")'"), Duration::from_secs(60)).unwrap_or_default();
        let libs: Vec<PathBuf> = out.lines().map(str::trim).filter(|l| l.starts_with('/')).map(PathBuf::from).collect();
        let mut known = KNOWN.lock().unwrap();
        known.get_or_insert_with(HashMap::new).insert(env, (!libs.is_empty()).then_some(libs));
    });
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn box_use_names_what_each_alias_is() {
        let text = "box::use(\n  shiny[NS, tags],\n  d = dplyr,\n  r / app,\n  r / log[log_info],\n  `my.mod` = ./helpers,\n)\nbox::use(ggplot2)";
        let u = uses(text);
        assert!(u.contains(&("shiny".into(), Target::Package("shiny".into()))), "{u:?}");
        assert!(u.contains(&("d".into(), Target::Package("dplyr".into()))));
        assert!(u.contains(&("app".into(), Target::Module(vec!["r".into(), "app".into()]))));
        assert!(u.contains(&("log".into(), Target::Module(vec!["r".into(), "log".into()]))));
        assert!(u.contains(&("my.mod".into(), Target::Module(vec![".".into(), "helpers".into()]))));
        assert!(u.contains(&("ggplot2".into(), Target::Package("ggplot2".into()))));
    }

    #[test]
    fn the_word_after_the_dollar() {
        assert_eq!(dollar_word("  shiny$shinyA"), Some(("shiny".into(), "shinyA".into())));
        assert_eq!(dollar_word("x <- app$"), Some(("app".into(), "".into())));
        assert_eq!(dollar_word("shinyA"), None);
    }

    #[test]
    fn a_local_module_completes_from_its_exports() {
        let d = std::env::temp_dir().join(format!("cove-box-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("r")).unwrap();
        std::fs::write(d.join("r/app.R"), "#' The ui\n#' @export\nui <- function(id) NULL\n\nhelper <- 1\n#' @export\nserver = function(id) NULL\n").unwrap();
        let file = d.join("run.r");
        std::fs::write(&file, "").unwrap();
        let text = "box::use(r / app)\napp$";
        let c = complete(file.to_str().unwrap(), text, "app$se", 6, 1, "").unwrap();
        assert_eq!(c.items, vec!["server"]);
        assert_eq!(c.start, 4);
        let all = complete(file.to_str().unwrap(), text, "app$", 4, 1, "").unwrap();
        assert_eq!(all.items, vec!["server", "ui"], "not helper: it is not exported");
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn a_module_says_how_each_name_is_called_and_where() {
        let d = std::env::temp_dir().join(format!("cove-box-intel-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(d.join("r")).unwrap();
        std::fs::write(
            d.join("r/app.r"),
            "#' The app's page\n#' @param id The module's namespace.\n#' @param request The Rook request.\n#' @export\nui_app <- function(id,\n                   request) {\n  NULL\n}\n\n#' @export\nserver_app = function(id) NULL\n",
        )
        .unwrap();
        std::fs::write(d.join("r/log.r"), "#' @export\nlog_info <- function(..., .envir = parent.frame()) NULL\n").unwrap();
        let file = d.join("app.R");
        let f = file.to_str().unwrap();
        let text = "box::use(shiny = shiny[tags], r / app, r / log[log_info])\nlocal_fn <- function(x, y = 2) x\n";
        // Completion: the signature and title beside each name.
        let c = complete(f, text, "app$ui", 6, 2, "").unwrap();
        assert_eq!(c.items, vec!["ui_app"]);
        assert_eq!(c.detail, vec!["ui_app(id, request) · The app's page"]);
        // Where it is, from a module, from an attach list, from this file.
        let i = resolve(f, text, "app$ui_app").unwrap();
        assert!(i.path.ends_with("r/app.r") && i.line == 5, "{i:?}");
        assert_eq!(i.params, vec![("id".into(), "The module's namespace.".into()), ("request".into(), "The Rook request.".into())]);
        assert!(resolve(f, text, "log_info").unwrap().path.ends_with("r/log.r"));
        assert_eq!(resolve(f, text, "local_fn").unwrap().line, 2);
        assert!(resolve(f, text, "app").unwrap().path.ends_with("r/app.r"));
        assert_eq!(resolve(f, text, "tags").unwrap().signature, "shiny::tags");
        assert_eq!(resolve(f, text, "nowhere"), None);
        // Bare words a box::use attaches.
        assert_eq!(attached_words(f, text, "log_", 4).unwrap().items, vec!["log_info"]);
        // Arguments inside a call, the ones given left out, over lines.
        let t2 = format!("{text}app$ui_app(\n  id = \"x\",\n  re");
        let c = complete(f, &t2, "  re", 4, 4, "").unwrap();
        assert_eq!(c.items, vec!["request = "]);
        assert_eq!(c.detail, vec!["The Rook request."]);
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn the_call_the_cursor_is_in() {
        assert_eq!(call_before("app$ui_app(\"app\", req"), Some(("app$ui_app".into(), vec![], "req".into())));
        assert_eq!(call_before("f(a = 1, b = g(2), "), Some(("f".into(), vec!["a".into(), "b".into()], "".into())));
        assert_eq!(call_before("f(a + "), None);
        assert_eq!(call_before("x <- 1"), None);
    }

    #[test]
    fn a_namespace_lists_its_exports() {
        let ns = "# Generated by roxygen2\nexport(\"conditionStackTrace<-\")\nexport(NS)\nexport(shinyApp)\nimport(htmltools)\n";
        assert_eq!(namespace_exports(ns), vec!["conditionStackTrace<-", "NS", "shinyApp"]);
    }
}

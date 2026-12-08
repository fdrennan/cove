//! The toolchain manager (operator, 2026-12-08: "CVMFS provides the software.
//! Environment resolution provides compatibility. Cove provides the
//! experience. ... Humans and agents consume the same infrastructure").
//!
//! One registry (toolchain/registry.json) says, per language, which tool
//! fills each role - format, diagnose, language server, test, build, debug,
//! repl - from which stack module, run how, and what its output means; a role
//! no tool fills says why. This file runs them: the editor asks through
//! Query::FormatCode / Diagnose / RunTests, agents through `cove tools`, and
//! both land in `format`, `diagnose` and `test` here. Nothing is installed
//! per project and nothing writes into the stack: every tool's caches go
//! under Cove's own cache folder (`caches` in the registry).
//!
//! The R and Python tools run in the project's environment - its pinned
//! modules (envs::pinned), else the Settings default - so the formatter and
//! linter see the packages the project's code runs with.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::Value;

use crate::api::{shell_quote, Diagnostic, ToolRole, ToolRun, Toolchain};

#[derive(Deserialize)]
struct Registry {
    languages: Vec<Lang>,
}

#[derive(Deserialize, Clone)]
pub(crate) struct Lang {
    pub id: String,
    pub name: String,
    extensions: Vec<String>,
    project_files: Vec<String>,
    modules: String,
    /// For `{env}`: which environment sets carry this language's packages,
    /// and the set loaded when the project's own does not (env/R/... has no
    /// Python, so a Python file in an R-pinned project gets env/Python).
    #[serde(default)]
    env: Option<EnvRule>,
    #[serde(default)]
    caches: serde_json::Map<String, Value>,
    roles: serde_json::Map<String, Value>,
    check: String,
}

#[derive(Deserialize, Clone)]
pub(crate) struct EnvRule {
    serves: Vec<String>,
    default: String,
}

/// The roles every language is described by, in the order they are shown.
pub const ROLES: [&str; 7] = ["format", "diagnose", "language_server", "test", "build", "debug", "repl"];

pub(crate) fn registry() -> &'static Vec<Lang> {
    static R: OnceLock<Vec<Lang>> = OnceLock::new();
    R.get_or_init(|| {
        serde_json::from_str::<Registry>(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/host/toolchain/registry.json")))
            .expect("toolchain/registry.json parses (a test holds it)")
            .languages
    })
}

/// The registry as JSON, for `cove tools registry`.
pub fn registry_json() -> &'static str {
    include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/src/host/toolchain/registry.json"))
}

/// The language a file is in, by its extension.
pub(crate) fn language_of(path: &Path) -> Option<&'static Lang> {
    let ext = path.extension()?.to_str()?;
    registry().iter().find(|l| l.extensions.iter().any(|e| e == ext))
}

pub(crate) fn language(id: &str) -> Option<&'static Lang> {
    registry().iter().find(|l| l.id == id)
}

/// The folder a file's project is: the nearest above it holding one of the
/// language's project files, or a Cove project (.cove/app.env), else the
/// file's own folder.
pub(crate) fn project_dir(path: &Path, lang: &Lang) -> PathBuf {
    let start = if path.is_dir() { path } else { path.parent().unwrap_or(Path::new(".")) };
    start
        .ancestors()
        .find(|d| lang.project_files.iter().any(|f| d.join(f).exists()) || d.join(".cove/app.env").is_file())
        .unwrap_or(start)
        .to_path_buf()
}

/// The modules a language's tools load in `dir`: `{env}` is the project's.
pub(crate) fn modules_for(lang: &Lang, role: &Value, dir: &Path) -> String {
    let m = role.get("modules").and_then(Value::as_str).unwrap_or(&lang.modules);
    if m == "{env}" {
        let chosen = crate::host::envs::pinned(dir).filter(|p| !p.trim().is_empty()).unwrap_or_else(|| crate::host::saved_settings().module);
        match &lang.env {
            Some(e) if !chosen.split_whitespace().any(|m| e.serves.iter().any(|p| m.starts_with(p.as_str()))) => e.default.clone(),
            _ => chosen,
        }
    } else {
        m.to_owned()
    }
}

pub(crate) fn role<'a>(lang: &'a Lang, name: &str) -> Option<&'a Value> {
    lang.roles.get(name)
}

pub(crate) fn tool_name(r: &Value) -> String {
    r.get("tool").and_then(Value::as_str).unwrap_or("").to_owned()
}

pub(crate) fn missing(r: Option<&Value>) -> Option<String> {
    match r {
        None => Some("not described for this language".into()),
        Some(r) => r.get("missing").and_then(Value::as_str).map(str::to_owned),
    }
}

/// A file's toolchain, every role filled or explained.
pub fn toolchain(path: &Path) -> Result<Toolchain, String> {
    let lang = language_of(path).ok_or_else(|| format!("{}: no language Cove knows by this file's extension", path.display()))?;
    let dir = project_dir(path, lang);
    let roles = ROLES
        .iter()
        .map(|r| {
            let v = role(lang, r);
            ToolRole { role: (*r).into(), tool: v.map(tool_name).unwrap_or_default(), missing: missing(v) }
        })
        .collect();
    Ok(Toolchain { language: lang.id.clone(), name: lang.name.clone(), project: dir.display().to_string(), modules: modules_for(lang, &Value::Null, &dir), roles })
}

/// Where a tool may write: Cove's cache, never the stack.
pub(crate) fn cache_root() -> PathBuf {
    crate::host::kernel::cache_dir().join("tools")
}

/// The shell that runs `run` for `lang` in `dir`: its modules loaded, its
/// caches pointed at Cove's folder, `{file}` and `{dir}` filled in.
pub(crate) fn shell(lang: &Lang, r: &Value, run: &str, dir: &Path, file: Option<&Path>) -> Result<String, String> {
    let modules = modules_for(lang, r, dir);
    let bring = if modules.trim().is_empty() { String::new() } else { crate::host::envs::prefix(&modules)? };
    let mut exports = String::new();
    for (k, v) in &lang.caches {
        let d = cache_root().join(v.as_str().unwrap_or(k));
        let _ = std::fs::create_dir_all(&d);
        exports.push_str(&format!("export {k}={}; ", shell_quote(&d.display().to_string())));
    }
    let run = run.replace("{dir}", &shell_quote(&dir.display().to_string())).replace("{file}", &file.map(|f| shell_quote(&f.display().to_string())).unwrap_or_default());
    Ok(format!("{bring}{exports}cd {} || exit 1; {run}", shell_quote(&dir.display().to_string())))
}

/// Runs `script` in bash with `input` on stdin; (exit code, stdout, stderr).
/// Past `limit` the process group is killed and the code is 124, as timeout(1).
pub(crate) fn exec(script: &str, input: Option<&str>, limit: Duration) -> Result<(i32, String, String), String> {
    let mut cmd = Command::new("bash");
    cmd.args(["-c", script]).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        cmd.process_group(0);
    }
    let mut child = cmd.spawn().map_err(|e| format!("bash: {e}"))?;
    if let (Some(text), Some(mut stdin)) = (input, child.stdin.take()) {
        let text = text.to_owned();
        std::thread::spawn(move || {
            let _ = stdin.write_all(text.as_bytes());
        });
    }
    let (mut out, mut err) = (child.stdout.take().unwrap(), child.stderr.take().unwrap());
    let o = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let e = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    let t0 = Instant::now();
    let code = loop {
        if let Some(st) = child.try_wait().map_err(|e| e.to_string())? {
            break st.code().unwrap_or(1);
        }
        if t0.elapsed() > limit {
            #[cfg(unix)]
            let _ = Command::new("kill").args(["-9", &format!("-{}", child.id())]).status();
            let _ = child.kill();
            let _ = child.wait();
            break 124;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    Ok((code, o.join().unwrap_or_default(), e.join().unwrap_or_default()))
}

pub(crate) fn tail(s: &str, n: usize) -> String {
    let lines: Vec<&str> = s.lines().collect();
    lines[lines.len().saturating_sub(n)..].join("\n")
}

fn absent(tool: &str, why: String) -> ToolRun {
    ToolRun { ok: false, tool: tool.into(), missing: Some(why), ..Default::default() }
}

/// `text` formatted for `path`'s language. The file is not written.
pub fn format(path: &Path, text: &str) -> Result<ToolRun, String> {
    let lang = language_of(path).ok_or_else(|| format!("{}: no language Cove knows by this file's extension", path.display()))?;
    let Some(r) = role(lang, "format") else { return Ok(absent("", "no formatter described".into())) };
    if let Some(why) = missing(Some(r)) {
        return Ok(absent("", why));
    }
    let dir = project_dir(path, lang);
    if r.get("via").and_then(Value::as_str) == Some("language_server") {
        return lsp_once::format(lang, &shell_for_server(lang, &dir)?, &dir, path, text).map(|mut t| {
            t.tool = tool_name(r);
            t
        });
    }
    let run = r.get("run").and_then(Value::as_str).unwrap_or("");
    let t0 = Instant::now();
    let (code, out, err) = exec(&shell(lang, r, run, &dir, Some(path))?, Some(text), Duration::from_secs(60))?;
    let ok = code == 0 && !out.trim().is_empty();
    let output = if ok { String::new() } else { tail(&format!("{out}{err}"), 30) };
    Ok(ToolRun { ok, tool: tool_name(r), text: ok.then_some(out), output, seconds: t0.elapsed().as_secs_f32(), ..Default::default() })
}

/// The file on disk checked by its language's diagnose tool.
pub fn diagnose(path: &Path) -> Result<ToolRun, String> {
    let lang = language_of(path).ok_or_else(|| format!("{}: no language Cove knows by this file's extension", path.display()))?;
    let Some(r) = role(lang, "diagnose") else { return Ok(absent("", "no diagnose tool described".into())) };
    if let Some(why) = missing(Some(r)) {
        return Ok(absent("", why));
    }
    let dir = project_dir(path, lang);
    let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if r.get("via").and_then(Value::as_str) == Some("language_server") {
        return lsp_once::diagnose(lang, &shell_for_server(lang, &dir)?, &dir, path, &text).map(|mut t| {
            t.tool = tool_name(r);
            t
        });
    }
    if let Some(n) = r.get("needs").and_then(Value::as_str) {
        if !dir.join(n).exists() {
            return Ok(absent(&tool_name(r), format!("{} checks a project with a {n}, and {} has none", tool_name(r), dir.display())));
        }
    }
    let run = r.get("run").and_then(Value::as_str).unwrap_or("");
    let t0 = Instant::now();
    let (code, out, err) = exec(&shell(lang, r, run, &dir, Some(path))?, None, Duration::from_secs(300))?;
    let kind = r.get("output").and_then(Value::as_str).unwrap_or("");
    let shown = path.strip_prefix(&dir).unwrap_or(path).display().to_string();
    let mut diagnostics = parse(kind, &out, &err, &shown);
    for d in &mut diagnostics {
        if d.source.is_empty() {
            d.source = tool_name(r);
        }
    }
    let ok = code != 124 && !diagnostics.iter().any(|d| d.severity == "error");
    let unread = diagnostics.is_empty() && code != 0;
    Ok(ToolRun { ok: ok && !unread, tool: tool_name(r), diagnostics, output: if unread { tail(&format!("{out}{err}"), 30) } else { String::new() }, seconds: t0.elapsed().as_secs_f32(), ..Default::default() })
}

/// The project's tests (or, for `role = "build"`, its build).
pub fn test(path: &Path, which: &str) -> Result<ToolRun, String> {
    let lang = language_of(path).or_else(|| detect(path)).ok_or_else(|| format!("{}: no language Cove knows here", path.display()))?;
    let Some(r) = role(lang, which) else { return Ok(absent("", format!("no {which} described"))) };
    if let Some(why) = missing(Some(r)) {
        return Ok(absent("", why));
    }
    let Some(run) = r.get("run").and_then(Value::as_str) else { return Ok(absent(&tool_name(r), r.get("note").and_then(Value::as_str).unwrap_or("nothing to run").to_owned())) };
    let dir = project_dir(path, lang);
    if let Some(n) = r.get("needs").and_then(Value::as_str) {
        if !dir.join(n).exists() {
            return Ok(absent(&tool_name(r), format!("{} runs in a project with a {n}, and {} has none", tool_name(r), dir.display())));
        }
    }
    if let Some(any) = r.get("needs_any").and_then(Value::as_array) {
        if !any.iter().filter_map(Value::as_str).any(|n| dir.join(n).exists()) {
            return Ok(absent(&tool_name(r), format!("{} found nothing to run in {}", tool_name(r), dir.display())));
        }
    }
    let t0 = Instant::now();
    let (code, out, err) = exec(&shell(lang, r, run, &dir, None)?, None, Duration::from_secs(1800))?;
    Ok(ToolRun { ok: code == 0, tool: tool_name(r), output: tail(&format!("{out}{err}"), 60), seconds: t0.elapsed().as_secs_f32(), ..Default::default() })
}

/// A folder's language, from the project files it holds.
pub(crate) fn detect(dir: &Path) -> Option<&'static Lang> {
    let dir = if dir.is_dir() { dir } else { dir.parent()? };
    dir.ancestors().find_map(|d| registry().iter().find(|l| l.project_files.iter().any(|f| !f.ends_with(".json") && d.join(f).is_file())))
}

/// How the language server of `lang` starts in `dir`.
pub(crate) fn shell_for_server(lang: &Lang, dir: &Path) -> Result<String, String> {
    let r = role(lang, "language_server").ok_or("no language server described")?;
    if let Some(why) = missing(Some(r)) {
        return Err(why);
    }
    shell(lang, r, r.get("run").and_then(Value::as_str).unwrap_or(""), dir, None)
}

/// What a tool printed, as diagnostics. `file` is the checked file, relative
/// to the project.
fn parse(kind: &str, out: &str, err: &str, file: &str) -> Vec<Diagnostic> {
    let both = format!("{out}\n{err}");
    let d = |line: u32, column: u32, severity: &str, message: &str, code: &str| Diagnostic { line: line.max(1), column: column.max(1), severity: severity.into(), message: message.trim().into(), code: code.into(), ..Default::default() };
    let num = |s: &str| s.trim().parse::<u32>().unwrap_or(1);
    match kind {
        // `{"reason":"compiler-message","message":{...}}` per line; the primary span says where.
        "cargo-json" => out
            .lines()
            .filter_map(|l| serde_json::from_str::<Value>(l).ok())
            .filter(|m| m["reason"] == "compiler-message")
            .filter_map(|m| {
                let msg = &m["message"];
                let span = msg["spans"].as_array()?.iter().find(|s| s["is_primary"] == true)?;
                let level = msg["level"].as_str().unwrap_or("warning");
                let sev = if level.starts_with("error") { "error" } else if level == "warning" { "warning" } else { "info" };
                let mut x = d(span["line_start"].as_u64()? as u32, span["column_start"].as_u64().unwrap_or(1) as u32, sev, msg["message"].as_str().unwrap_or(""), msg["code"]["code"].as_str().unwrap_or(""));
                x.file = span["file_name"].as_str().unwrap_or("").into();
                Some(x)
            })
            .collect(),
        // lintr as a data frame: line_number, column_number, type, message, linter.
        "lintr-json" => serde_json::from_str::<Vec<Value>>(out.trim()).unwrap_or_default()
            .iter()
            .map(|l| {
                let sev = match l["type"].as_str().unwrap_or("") { "error" => "error", "warning" => "warning", "style" => "style", _ => "info" };
                d(l["line_number"].as_u64().unwrap_or(1) as u32, l["column_number"].as_u64().unwrap_or(1) as u32, sev, l["message"].as_str().unwrap_or(""), l["linter"].as_str().unwrap_or(""))
            })
            .collect(),
        // A JSON array from the syntax check, then mypy's `f:l:c: error: msg  [code]`.
        "python-mixed" => {
            let mut v: Vec<Diagnostic> = out.lines().find(|l| l.trim_start().starts_with('[')).and_then(|l| serde_json::from_str::<Vec<Value>>(l).ok()).unwrap_or_default().iter()
                .map(|x| { let mut y = d(x["line"].as_u64().unwrap_or(1) as u32, x["column"].as_u64().unwrap_or(1) as u32, "error", x["message"].as_str().unwrap_or(""), "syntax"); y.source = "python".into(); y })
                .collect();
            v.extend(out.lines().filter_map(|l| {
                let (loc, rest) = l.split_once(": ")?;
                let mut p = loc.rsplitn(3, ':');
                let (c, ln) = (p.next()?, p.next()?);
                let (sev, msg) = rest.split_once(": ")?;
                if !matches!(sev, "error" | "warning" | "note") { return None; }
                let (msg, code) = msg.rsplit_once("  [").map(|(m, c)| (m, c.trim_end_matches(']'))).unwrap_or((msg, ""));
                let mut y = d(num(ln), num(c), if sev == "note" { "info" } else { sev }, msg, code);
                y.source = "mypy".into();
                Some(y)
            }));
            v
        }
        // `ParseError:\n# Error @ a.jl:4:13\n...` per error.
        "julia-parse" => both.split("ParseError:").skip(1).filter_map(|blk| {
            let at = blk.lines().find_map(|l| l.split_once("@ ").map(|(_, r)| r.trim().to_owned()))?;
            let mut p = at.rsplitn(3, ':');
            let (c, ln) = (p.next()?, p.next()?);
            let msg = blk.lines().skip_while(|l| !l.contains("@ ")).skip(1).filter(|l| !l.trim().is_empty() && l.trim() != "#").collect::<Vec<_>>().join(" ");
            Some(d(num(ln), num(c), "error", &format!("syntax error near: {}", msg.chars().take(160).collect::<String>()), "parse"))
        }).collect(),
        // `a.ts(1,7): error TS2322: message`
        "tsc" => out.lines().filter_map(|l| {
            let (loc, rest) = l.split_once("): ")?;
            let (f, lc) = loc.rsplit_once('(')?;
            let (ln, c) = lc.split_once(',')?;
            let (head, msg) = rest.split_once(": ")?;
            let (sev, code) = head.split_once(' ').unwrap_or((head, ""));
            let mut y = d(num(ln), num(c), sev, msg, code);
            y.file = f.into();
            Some(y)
        }).collect(),
        // `a.sh: line 2: syntax error near unexpected token`
        "bash-n" => err.lines().filter_map(|l| {
            let (_, rest) = l.split_once(": line ")?;
            let (ln, msg) = rest.split_once(": ")?;
            Some(d(num(ln), 1, "error", msg, "syntax"))
        }).collect(),
        // `c.c:1:21: error: expected expression`
        "gcc" => both.lines().filter_map(|l| {
            let mut p = l.splitn(5, ':');
            let (f, ln, c, sev, msg) = (p.next()?, p.next()?, p.next()?, p.next()?.trim(), p.next()?);
            if !matches!(sev, "error" | "warning" | "note" | "fatal error") || ln.trim().parse::<u32>().is_err() { return None; }
            let mut y = d(num(ln), num(c), if sev == "fatal error" { "error" } else if sev == "note" { "info" } else { sev }, msg, "");
            y.file = f.into();
            Some(y)
        }).collect(),
        _ => Vec::new(),
    }
    .into_iter()
    .map(|mut x| {
        if x.file.is_empty() {
            x.file = file.into();
        }
        x
    })
    .collect()
}

pub mod cli;
pub(crate) mod lsp_once;
pub(crate) mod matrix;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_parses_and_every_language_names_every_role() {
        for l in registry() {
            for r in ROLES {
                if r == "build" {
                    continue;
                }
                assert!(l.roles.contains_key(r), "{}: no {r} (a role with no tool says `missing`)", l.id);
            }
            for (name, v) in &l.roles {
                assert!(v.get("tool").is_some() || v.get("missing").is_some(), "{}: {name} has neither a tool nor a reason", l.id);
                assert!(v.get("missing").is_some() || v.get("run").is_some() || v.get("via").is_some() || v.get("note").is_some(), "{}: {name} names a tool but not how it runs", l.id);
            }
            assert!(!l.check.is_empty(), "{}: no health check", l.id);
        }
    }

    #[test]
    fn a_file_finds_its_language_and_project() {
        let d = std::env::temp_dir().join(format!("tc-detect-{}", std::process::id()));
        std::fs::create_dir_all(d.join("src")).unwrap();
        std::fs::write(d.join("Cargo.toml"), "[package]\nname = \"x\"\n").unwrap();
        let f = d.join("src/main.rs");
        let l = language_of(&f).unwrap();
        assert_eq!(l.id, "rust");
        assert_eq!(project_dir(&f, l), d);
        assert_eq!(language_of(Path::new("a.R")).unwrap().id, "r");
        assert_eq!(language_of(Path::new("x.qmd")).unwrap().id, "quarto");
        assert!(language_of(Path::new("x.unknown")).is_none());
        let _ = std::fs::remove_dir_all(&d);
    }

    #[test]
    fn each_parser_reads_what_its_tool_printed() {
        // Each `out` is a tool's own output, captured on this stack 2026-12-08.
        let lintr = r#"[{"filename":"/t/a.R","line_number":1,"column_number":2,"type":"style","message":"Put spaces around all infix operators.","line":"f<-function(x){x+1}","linter":"infix_spaces_linter"}]"#;
        let v = parse("lintr-json", lintr, "", "a.R");
        assert_eq!((v[0].line, v[0].column, v[0].severity.as_str(), v[0].code.as_str()), (1, 2, "style", "infix_spaces_linter"));
        let tsc = "a.ts(1,7): error TS2322: Type 'string' is not assignable to type 'number'.\n";
        let v = parse("tsc", tsc, "", "a.ts");
        assert_eq!((v[0].line, v[0].column, v[0].severity.as_str(), v[0].code.as_str()), (1, 7, "error", "TS2322"));
        let mypy = "[]\nb.py:2:16: error: Unsupported operand types for + (\"int\" and \"str\")  [operator]\n";
        let v = parse("python-mixed", mypy, "", "b.py");
        assert_eq!((v[0].line, v[0].column, v[0].code.as_str(), v[0].source.as_str()), (2, 16, "operator", "mypy"));
        let syn = "[{\"line\": 3, \"column\": 9, \"severity\": \"error\", \"message\": \"invalid syntax\", \"code\": \"syntax\"}]\n";
        assert_eq!(parse("python-mixed", syn, "", "b.py")[0].line, 3);
        let jl = "ParseError:\n# Error @ a.jl:4:13\nend\nfunction g(\n#\n";
        let v = parse("julia-parse", jl, "", "a.jl");
        assert_eq!((v[0].line, v[0].column), (4, 13));
        let bash = "a.sh: line 2: syntax error near unexpected token `then'\na.sh: line 2: `if then'\n";
        let v = parse("bash-n", "", bash, "a.sh");
        assert_eq!((v[0].line, v[0].severity.as_str()), (2, "error"));
        let clang = "c.c:1:21: error: expected expression\n1 error generated.\n";
        let v = parse("gcc", "", clang, "c.c");
        assert_eq!((v.len(), v[0].line, v[0].column), (1, 1, 21));
        let cargo = r#"{"reason":"compiler-message","message":{"level":"warning","message":"unused variable: `x`","code":{"code":"unused_variables"},"spans":[{"is_primary":true,"file_name":"src/main.rs","line_start":1,"column_start":16}]}}"#;
        let v = parse("cargo-json", cargo, "", "src/main.rs");
        assert_eq!((v[0].line, v[0].column, v[0].code.as_str(), v[0].file.as_str()), (1, 16, "unused_variables", "src/main.rs"));
    }
}

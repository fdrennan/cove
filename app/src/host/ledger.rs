//! The record of what a person did in Cove (operator, 2026-12-15: "cove
//! should have a record of the threads and the domains that are worked in
//! cove over time, basically a place of record for all of the UI actions
//! that are taken").
//!
//! Every action the UI asks of the machine is a `Query`, so the record is
//! kept where every query arrives (server.rs /api/q, backend.rs on the
//! desktop): one JSON line per action, appended to the person's own
//! `~/.local/share/cove/ledger/<YYYY-MM>.jsonl`. Appended, never rewritten,
//! and kept in their home, so it is theirs and it is the same whichever
//! browser or desktop they came from.
//!
//! What is an action: every query but the ones that only read or poll
//! (`READS`), so a query added later is recorded unless someone says it only
//! reads. What a line holds: when, the query's name, the domain it touched,
//! and a short description built from its small fields - never a file's
//! text, a message's words, a key or a terminal's keystrokes (`HIDDEN`), and
//! what is left goes through `mask_secrets`.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde_json::Value;

use crate::api::{civil, LedgerDomain, LedgerEntry, LedgerView, Query};

/// Queries that only read, poll or describe: not actions.
const READS: &[&str] = &[
    "probe", "settings", "modules", "poll", "complete", "code_complete", "r_intel", "toolchain", "diagnose", "plot", "site_icon", "packages", "view",
    "stack_job", "render_job", "list_domains", "starter_policy", "project_rtk", "push_job", "boxes", "host_vitals", "box_job", "archive_job", "site_gate",
    "site_progress", "claude_status", "open_ai_status", "local_models", "aws_status", "account", "agent_poll", "agent_history", "agent_busy", "term",
    "term_write", "domain_quote", "project_names", "inbox", "serving", "package_flow", "recap", "recap_brief", "spoken", "list_dir", "tree", "read_file",
    "app_log", "slurm", "slurm_log", "schedules", "schedule_log", "site_requests", "grep", "glimpse", "app_type", "deploy_job", "app_status", "app_job", "jobs", "posit_status",
    "posit_account", "posit_job", "app_supervision", "versions", "app_versions", "git_changes", "git_diff", "git_status", "git_branches", "git_file_at", "mcp_grants",
    "app_route", "easyconfig", "stamps", "source_status", "candidate_job", "db_schema", "db_rows", "db_row", "storage", "manifests", "manifest",
    "install_info", "install_job", "my_builds", "ledger", "ledger_note", "project_rename_job",
];

/// Messages' questions that only read.
const MESSENGER_READS: &[&str] = &["inbox", "find", "file", "referrals", "requests", "request_seen", "pictures"];

/// Fields never written to the record: what a person wrote or keeps secret.
const HIDDEN: &[&str] = &[
    "text", "input", "content", "body", "data", "b64", "bytes", "key", "secret", "token", "password", "fields", "value", "settings", "files",
    "screenshots", "trying", "reply", "asked", "patch", "sql", "code", "prompt", "what",
];

/// Fields whose first line is the action's own description.
const FIRST_LINE: &[&str] = &["prompt", "code", "what", "sql"];

const MAX_WHAT: usize = 200;

fn dir() -> PathBuf {
    std::env::var_os("XDG_DATA_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(crate::host::home()).join(".local/share"))
        .join("cove/ledger")
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs())
}

/// The query's name and its fields, as the wire has them.
fn tag(q: &Value) -> &str {
    q.get("q").and_then(Value::as_str).unwrap_or("")
}

/// Whether this query is something the person did, not a read.
fn is_action(v: &Value) -> bool {
    let t = tag(v);
    if READS.contains(&t) {
        return false;
    }
    let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or("");
    match t {
        "agent_queue" => s("op") != "list",
        "messenger" => v.get("ask").is_some_and(|a| !MESSENGER_READS.contains(&tag(a))),
        // These read unless they are given what to change.
        "app_access" => !s("level").is_empty(),
        "app_viewer" => v.get("on").is_some_and(|o| !o.is_null()),
        "record" => v.get("capture").and_then(Value::as_bool) == Some(true),
        "image" => !matches!(s("verb"), "" | "status" | "job"),
        _ => true,
    }
}

/// Whether `q` goes in the record (multiuser.rs asks before telling a session).
pub fn records(q: &Query) -> bool {
    serde_json::to_value(q).is_ok_and(|v| is_action(&v))
}

/// The domain a path is in: the folder after `domains/` or `projects/`
/// (past an owner folder, whose name has no dot), else the first folder
/// under the projects root.
fn domain_in_path(p: &str, root: &Path) -> Option<String> {
    let parts: Vec<&str> = p.split('/').filter(|s| !s.is_empty()).collect();
    for (i, s) in parts.iter().enumerate() {
        if matches!(*s, "domains" | "projects") {
            let next = parts.get(i + 1)?;
            return Some(match parts.get(i + 2) {
                // src/domains/<owner>/<host>: an owner's folder has no dot.
                // Only there - a project's file `x.R` is no domain.
                Some(n) if *s == "domains" && !next.contains('.') && n.contains('.') => (*n).to_owned(),
                _ => (*next).to_owned(),
            });
        }
    }
    let rest = Path::new(p).strip_prefix(root).ok()?;
    rest.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned())
}

/// The domain a query touched: its own `domain` or `host`, else the one a
/// path in it names, else the project open in the consoles.
fn domain_of(v: &Value, open: impl FnOnce() -> String, root: &Path) -> String {
    for k in ["domain", "host"] {
        if let Some(d) = v.get(k).and_then(Value::as_str).filter(|d| !d.trim().is_empty()) {
            return d.trim().to_owned();
        }
    }
    let mut paths = Vec::new();
    for k in ["path", "dir", "cwd", "to"] {
        if let Some(p) = v.get(k).and_then(Value::as_str) {
            paths.push(p.to_owned());
        }
    }
    if let Some(Value::Array(at)) = v.get("at") {
        if let Some(p) = at.first().and_then(Value::as_str) {
            paths.push(p.to_owned());
        }
    }
    if let Some(d) = paths.iter().find_map(|p| domain_in_path(p, root)) {
        return d;
    }
    let o = open();
    domain_in_path(&o, root).or_else(|| Path::new(&o).file_name().map(|n| n.to_string_lossy().into_owned())).unwrap_or_default()
}

fn clip(s: &str, n: usize) -> String {
    let s = s.trim();
    if s.chars().count() <= n {
        s.to_owned()
    } else {
        format!("{}…", s.chars().take(n).collect::<String>().trim_end())
    }
}

/// A short description: the first line of the code or prompt, then the
/// small fields as `name value`, secrets masked.
fn what_of(v: &Value) -> String {
    let mut out = Vec::new();
    for k in FIRST_LINE {
        if let Some(s) = v.get(*k).and_then(Value::as_str) {
            if let Some(l) = s.lines().map(str::trim).find(|l| !l.is_empty()) {
                out.push(clip(l, 120));
            }
        }
    }
    let skip = |k: &str| k == "q" || k == "domain" || k == "host" || HIDDEN.contains(&k);
    if let Value::Object(m) = v {
        for (k, x) in m {
            if skip(k) {
                continue;
            }
            let s = match x {
                Value::String(s) if !s.trim().is_empty() && s.len() <= 160 && !s.contains('\n') => s.trim().to_owned(),
                Value::Number(n) => n.to_string(),
                Value::Bool(true) => "yes".to_owned(),
                Value::Object(_) if k == "ask" && !tag(x).is_empty() => tag(x).replace('_', " "),
                _ => continue,
            };
            out.push(format!("{} {s}", k.replace('_', " ")));
        }
    }
    clip(&crate::host::mask_secrets(&out.join(" · ")), MAX_WHAT)
}

/// The line kept for `q`, or None when it only reads.
fn entry(q: &Query, at: u64, open: impl FnOnce() -> String, root: &Path) -> Option<LedgerEntry> {
    let v = serde_json::to_value(q).ok()?;
    if !is_action(&v) {
        return None;
    }
    Some(LedgerEntry { at, act: tag(&v).to_owned(), domain: domain_of(&v, open, root), what: what_of(&v) })
}

fn month_file(dir: &Path, at: u64) -> PathBuf {
    let (y, m, _) = civil((at / 86_400) as i64);
    dir.join(format!("{y:04}-{m:02}.jsonl"))
}

/// Record `q` if it is an action. Never fails the query: a record that cannot
/// be written is skipped.
pub fn note(q: &Query) {
    let open = || crate::host::project_dir(&crate::host::saved_settings());
    let root = crate::host::projects_root(&crate::host::saved_settings());
    let Some(e) = entry(q, now(), open, &root) else { return };
    let _ = append(&dir(), &e);
}

fn append(dir: &Path, e: &LedgerEntry) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let mut line = serde_json::to_string(e).map_err(std::io::Error::other)?;
    line.push('\n');
    // One write of a whole line, with O_APPEND: two sessions writing at once
    // never interleave inside a line.
    std::fs::OpenOptions::new().create(true).append(true).open(month_file(dir, e.at))?.write_all(line.as_bytes())
}

/// The record of the last `days`, newest first (at most `limit` lines), and
/// every domain in it with its counts. `domain` "" is all of them.
pub fn read(days: u32, domain: &str, limit: usize) -> LedgerView {
    read_in(&dir(), now(), days, domain, limit)
}

fn read_in(dir: &Path, now: u64, days: u32, domain: &str, limit: usize) -> LedgerView {
    let days = days.clamp(1, 3660);
    let since = now.saturating_sub(u64::from(days) * 86_400);
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "jsonl")).collect();
    files.sort();
    let first = month_file(dir, since);
    let mut all: Vec<LedgerEntry> = Vec::new();
    for f in files.into_iter().filter(|f| *f >= first) {
        let Ok(text) = std::fs::read_to_string(&f) else { continue };
        all.extend(text.lines().filter_map(|l| serde_json::from_str::<LedgerEntry>(l).ok()).filter(|e| e.at >= since));
    }
    all.sort_by_key(|e| std::cmp::Reverse(e.at));
    let mut domains: Vec<LedgerDomain> = Vec::new();
    for e in &all {
        let name = if e.domain.is_empty() { "" } else { e.domain.as_str() };
        let d = match domains.iter_mut().find(|d| d.domain == name) {
            Some(d) => d,
            None => {
                domains.push(LedgerDomain { domain: name.to_owned(), last: e.at, ..Default::default() });
                domains.last_mut().unwrap()
            }
        };
        d.actions += 1;
        d.first = e.at;
        if e.act == "agent_run" {
            d.threads += 1;
        }
    }
    let total = all.len();
    let entries = all.into_iter().filter(|e| domain.is_empty() || e.domain == domain).take(limit).collect();
    LedgerView { entries, domains, total, days }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api::Lang;

    fn root() -> PathBuf {
        PathBuf::from("/home/p/.cove/projects")
    }

    #[test]
    fn reads_are_not_actions_and_new_queries_are() {
        assert!(entry(&Query::Probe, 1, String::new, &root()).is_none());
        assert!(entry(&Query::TermWrite { id: 1, input: "hunter2\r".into() }, 1, String::new, &root()).is_none());
        assert!(entry(&Query::AppAccess { host: "a.ndexr.io".into(), level: String::new() }, 1, String::new, &root()).is_none());
        let e = entry(&Query::AppAccess { host: "a.ndexr.io".into(), level: "public".into() }, 1, String::new, &root()).unwrap();
        assert_eq!((e.act.as_str(), e.domain.as_str(), e.what.as_str()), ("app_access", "a.ndexr.io", "level public"));
    }

    #[test]
    fn the_domain_comes_from_the_query_its_path_or_the_open_project() {
        let w = Query::WriteFile { path: "/home/ubuntu/ndexr/src/domains/drennanfreddy/cove.ndexr.io/app/src/main.rs".into(), text: "secret words".into() };
        let e = entry(&w, 1, String::new, &root()).unwrap();
        assert_eq!(e.domain, "cove.ndexr.io");
        assert!(!e.what.contains("secret words"), "{}", e.what);
        let e = entry(&Query::FileOp { op: "file".into(), path: "/home/p/.cove/projects/myapp/x.R".into(), to: String::new() }, 1, String::new, &root()).unwrap();
        assert_eq!(e.domain, "myapp");
        let ev = Query::Eval { lang: Lang::R, code: "\n  x <- read.csv('a.csv')\nsummary(x)".into(), at: None };
        let e = entry(&ev, 1, || "/home/p/.cove/projects/birds".into(), &root()).unwrap();
        assert_eq!(e.domain, "birds");
        assert!(e.what.starts_with("x <- read.csv('a.csv')"), "{}", e.what);
    }

    #[test]
    fn an_agent_turn_is_a_thread_and_secrets_are_masked() {
        let q = Query::AgentRun { domain: "b.ndexr.io".into(), prompt: "set api_key=sk-abcdefghijklmnop then deploy\nmore".into(), model: "opus".into(), cwd: None, mode: None, fresh: false };
        let e = entry(&q, 1, String::new, &root()).unwrap();
        assert_eq!(e.act, "agent_run");
        assert!(!e.what.contains("sk-abcdefghijklmnop"), "{}", e.what);
        assert!(!e.what.contains("more"), "{}", e.what);
    }

    #[test]
    fn the_record_reads_back_newest_first_with_its_domains() {
        let d = std::env::temp_dir().join(format!("cove-ledger-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        let day = 86_400;
        let now = 20_000 * day;
        let e = |at, act: &str, domain: &str| LedgerEntry { at, act: act.into(), domain: domain.into(), what: String::new() };
        // One line in last month's file, past the window: not read.
        append(&d, &e(now - 40 * day, "write_file", "old.io")).unwrap();
        append(&d, &e(now - 2 * day, "agent_run", "a.io")).unwrap();
        append(&d, &e(now - day, "write_file", "a.io")).unwrap();
        append(&d, &e(now - 10, "eval", "b.io")).unwrap();
        let v = read_in(&d, now, 30, "", 100);
        assert_eq!(v.entries.iter().map(|e| e.act.as_str()).collect::<Vec<_>>(), ["eval", "write_file", "agent_run"]);
        assert_eq!(v.domains.len(), 2);
        let a = v.domains.iter().find(|x| x.domain == "a.io").unwrap();
        assert_eq!((a.actions, a.threads, a.first, a.last), (2, 1, now - 2 * day, now - day));
        assert_eq!(read_in(&d, now, 30, "a.io", 100).entries.len(), 2);
        assert_eq!(read_in(&d, now, 60, "", 100).total, 4);
        let _ = std::fs::remove_dir_all(&d);
    }
}

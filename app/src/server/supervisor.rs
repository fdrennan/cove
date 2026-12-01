//! Every routed project app kept up, for `cove multiuser` (operator,
//! 2026-12-01, docs/replace-ndexr-repo.md step 2: Cove starts every routed app
//! at boot and restarts it on a crash). Before it, nothing did: 65 port apps
//! on cove.ndexr.io's box ran under 13 hand-made systemd units or as bare
//! `up.sh` processes, and a crash or a reboot left the rest down until someone
//! pressed Up.
//!
//! What is served is the routes table (routes.rs), the one list; this module
//! never scans projects itself. Beside it, in the same routes.db:
//!
//!   apps(project_dir, owner, desired, restarts, window_started, last_start,
//!        last_ok, last_error, state)
//!
//! **Desired state is what makes it safe.** An app is supervised only once
//! Cove has seen it wanted up: the person pressed Up (multiuser hooks
//! Query::AppAction), or the supervisor found its port answering. Down sets
//! `desired = 'down'` and the supervisor leaves it alone until the next Up.
//! An app never seen up is never started. The table is on disk, so after a
//! reboot every `desired = 'up'` app comes back.
//!
//! Every 20 s, for each `desired = 'up'` app with a route:
//! - its APP_HEALTH answers 200 on its port: `state = 'up'`;
//! - something holds the port but does not answer: `state = 'held'`, and it is
//!   never started over it (up.sh would refuse; a stray process is a person's
//!   to look at);
//! - an up.sh, down.sh or build is running in the folder, or the person
//!   pressed Up or Down in the last 30 s: left to that;
//! - an enabled systemd unit runs in the folder (the hand-made `cove-app-*`,
//!   `app-*`, commons, front units): `state = 'unit'`, left to systemd, so
//!   the two never race for the port. Retire the unit and the supervisor
//!   takes the app over;
//! - nothing answers: its `.cove/up.sh` runs as the folder's owner, as Cove's
//!   Up button runs it (apps.rs action: the project's variables exported, a
//!   login shell), at most 5 starts in a 10-minute window. The sixth is not
//!   made: `state = 'failing'` with the tail of the last start's output, and
//!   the next window starts it again.
//!
//! `supervise = false` in /etc/cove/multiuser.conf turns it off.

use std::collections::{HashMap, HashSet};
use std::ffi::{CStr, CString};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};

/// Starts allowed in one window, and the window's length.
pub const MAX_STARTS: i64 = 5;
pub const WINDOW_SECS: u64 = 600;
/// How often every app is looked at.
pub const EVERY: Duration = Duration::from_secs(20);
/// After a press of Up or Down, the person's own job has the app this long
/// before anything here may act (it then shows as a running up.sh).
pub const PRESS_GRACE: Duration = Duration::from_secs(30);
/// Not before the machine has been up this long: units that still start some
/// apps (cove-app-*, app-*, user units) get to bind their ports first.
pub const BOOT_SETTLE_SECS: f64 = 180.0;
/// up.sh waits up to 600 s for a first start; a little more, then it is ended.
const UP_TIMEOUT: Duration = Duration::from_secs(660);
/// Starts running at once, so a reboot does not start 65 apps together.
const PARALLEL: usize = 6;

/// One app's row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct App {
    pub project_dir: String,
    pub owner: String,
    pub desired: String,
    pub restarts: i64,
    pub window_started: Option<u64>,
    pub last_start: Option<u64>,
    pub last_ok: Option<u64>,
    pub last_error: Option<String>,
    pub state: String,
}

/// What its port says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seen {
    /// APP_HEALTH answers 200.
    Answering,
    /// Something listens but does not answer 200.
    Held,
    /// Nothing listens.
    Silent,
}

/// What to do about it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// Not wanted up, or someone else is on it: nothing.
    Leave,
    /// Up.
    Fine,
    /// Port held by something that does not answer: never started over it.
    Held,
    /// Start it (the start is already counted).
    Start,
    /// Out of starts this window.
    Failing,
}

/// The one decision, with no machine in it: what `a` needs when its port is
/// `seen` at `now`, `busy` when a person's or agent's up/down/build is running
/// in the folder. Updates the row to match.
pub fn step(a: &mut App, seen: Seen, busy: bool, now: u64) -> Step {
    if a.desired != "up" {
        return Step::Leave;
    }
    if seen == Seen::Answering {
        a.state = "up".into();
        a.last_ok = Some(now);
        a.last_error = None;
        return Step::Fine;
    }
    if busy {
        return Step::Leave;
    }
    if seen == Seen::Held {
        a.state = "held".into();
        return Step::Held;
    }
    if a.window_started.is_none_or(|w| now.saturating_sub(w) >= WINDOW_SECS) {
        a.window_started = Some(now);
        a.restarts = 0;
    }
    if a.restarts >= MAX_STARTS {
        a.state = "failing".into();
        return Step::Failing;
    }
    a.restarts += 1;
    a.last_start = Some(now);
    a.state = "starting".into();
    Step::Start
}

/// How a start ended: `ok` = up.sh succeeded and the port answers; `tail` is
/// the end of what it printed.
pub fn finished(a: &mut App, ok: bool, tail: &str, now: u64) {
    if ok {
        a.state = "up".into();
        a.last_ok = Some(now);
        a.last_error = None;
    } else {
        a.state = if a.restarts >= MAX_STARTS { "failing" } else { "down" }.into();
        a.last_error = Some(tail.to_owned());
    }
}

/// A person pressed Up or Down. Up wants it up from now with a fresh budget
/// of starts; Down wants it left down. None for any other verb.
pub fn press(a: Option<App>, project_dir: &str, owner: &str, verb: &str) -> Option<App> {
    let mut a = a.unwrap_or_else(|| App { project_dir: project_dir.into(), owner: owner.into(), state: "unknown".into(), ..Default::default() });
    a.owner = owner.into();
    match verb {
        "up" => {
            a.desired = "up".into();
            a.restarts = 0;
            a.window_started = None;
            a.last_error = None;
        }
        "down" => {
            a.desired = "down".into();
            a.state = "down".into();
        }
        _ => return None,
    }
    Some(a)
}

// ── the table ───────────────────────────────────────────────────────────────

/// Made if new, in routes.db (routes.rs open makes the routes table).
pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let c = crate::server::routes::open(path)?;
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS apps(
            project_dir TEXT PRIMARY KEY,
            owner TEXT NOT NULL,
            desired TEXT NOT NULL CHECK(desired IN ('up','down')),
            restarts INTEGER NOT NULL DEFAULT 0,
            window_started TEXT,
            last_start TEXT,
            last_ok TEXT,
            last_error TEXT,
            state TEXT NOT NULL DEFAULT 'unknown'
        );",
    )?;
    Ok(c)
}

const COLS: &str = "project_dir, owner, desired, restarts, CAST(strftime('%s', window_started) AS INTEGER), CAST(strftime('%s', last_start) AS INTEGER), CAST(strftime('%s', last_ok) AS INTEGER), last_error, state";

fn row(r: &rusqlite::Row) -> rusqlite::Result<App> {
    let t = |i: usize| r.get::<_, Option<i64>>(i).map(|v| v.map(|v| v as u64));
    Ok(App { project_dir: r.get(0)?, owner: r.get(1)?, desired: r.get(2)?, restarts: r.get(3)?, window_started: t(4)?, last_start: t(5)?, last_ok: t(6)?, last_error: r.get(7)?, state: r.get(8)? })
}

pub fn get(c: &Connection, project_dir: &str) -> Option<App> {
    c.query_row(&format!("SELECT {COLS} FROM apps WHERE project_dir = ?1"), params![project_dir], row).optional().ok().flatten()
}

/// Times as ISO 8601 UTC text, written by SQLite from seconds.
pub fn put(c: &Connection, a: &App) -> rusqlite::Result<()> {
    let iso = |t: Option<u64>| t.map(|t| t as i64);
    c.execute(
        "INSERT INTO apps(project_dir, owner, desired, restarts, window_started, last_start, last_ok, last_error, state)
         VALUES (?1, ?2, ?3, ?4, strftime('%Y-%m-%dT%H:%M:%SZ', ?5, 'unixepoch'), strftime('%Y-%m-%dT%H:%M:%SZ', ?6, 'unixepoch'),
                 strftime('%Y-%m-%dT%H:%M:%SZ', ?7, 'unixepoch'), ?8, ?9)
         ON CONFLICT(project_dir) DO UPDATE SET owner = excluded.owner, desired = excluded.desired, restarts = excluded.restarts,
             window_started = excluded.window_started, last_start = excluded.last_start, last_ok = excluded.last_ok,
             last_error = excluded.last_error, state = excluded.state",
        params![a.project_dir, a.owner, a.desired, a.restarts, iso(a.window_started), iso(a.last_start), iso(a.last_ok), a.last_error, a.state],
    )
    .map(|_| ())
}

/// One route per project folder, the scan's row first (a manual alias to the
/// same folder is the same app): (owner, project_dir, port). Only `app` rows
/// with a port: a `module` row (port 0) is served by its domain host, which
/// is an app row of its own, keyed `<domain>@<owner>` (routes.rs `via`) - not
/// a request name, so it is kept whatever `domain` is. Other rows only under
/// `domain`.
pub fn routed(c: &Connection, domain: &str) -> Vec<(String, String, u16)> {
    let Ok(mut st) = c.prepare("SELECT host, owner, project_dir, port FROM routes WHERE kind = 'app' AND port > 0 ORDER BY source = 'scan' DESC, host") else { return Vec::new() };
    let rows = st.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?, r.get::<_, String>(2)?, r.get::<_, i64>(3)?)));
    let mut seen = HashSet::new();
    rows.map(|it| it.flatten().filter(|(h, ..)| h.contains('@') || crate::server::routes::under(h, domain)).filter(|(_, _, d, _)| seen.insert(d.clone())).map(|(_, o, d, p)| (o, d, p as u16)).collect()).unwrap_or_default()
}

// ── the loop ────────────────────────────────────────────────────────────────

struct Live {
    db: Mutex<Connection>,
    min_uid: u32,
    /// A person whose projects run as another account (multiuser.conf
    /// run-as: drennanfreddy -> ubuntu).
    run_as: HashMap<String, String>,
    /// Folders a start of ours is running in.
    starting: Mutex<HashSet<String>>,
    /// Folders a person pressed Up or Down on, and when.
    pressed: Mutex<Vec<(String, Instant)>>,
    logs: PathBuf,
}

static LIVE: OnceLock<Live> = OnceLock::new();

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Open `path` (routes.db) and look at every routed app every 20 s, on a
/// thread of its own. An app runs as its route's owner, or the account
/// `run_as` names for them; accounts below `min_uid` (and root) never.
pub fn start(path: &Path, min_uid: u32, run_as: HashMap<String, String>) -> Result<(), String> {
    let db = open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let logs = path.parent().unwrap_or(Path::new("/var/lib/cove")).join("supervisor");
    let _ = std::fs::create_dir_all(&logs);
    LIVE.set(Live { db: Mutex::new(db), min_uid: min_uid.max(1), run_as, starting: Default::default(), pressed: Default::default(), logs }).map_err(|_| "supervisor started twice".to_owned())?;
    std::thread::spawn(|| loop {
        // Routes come on with their scan (routes.rs start); until then, and on
        // a server with no domain, nothing is routed and nothing supervised.
        if let Some(domain) = crate::server::routes::domain() {
            tick(LIVE.get().unwrap(), domain);
        }
        std::thread::sleep(EVERY);
    });
    Ok(())
}

fn uptime() -> f64 {
    std::fs::read_to_string("/proc/uptime").ok().and_then(|t| t.split_whitespace().next()?.parse().ok()).unwrap_or(f64::MAX)
}

fn tick(live: &Live, domain: &str) {
    let routes = routed(&live.db.lock().unwrap(), domain);
    let busy = busy_dirs();
    let units = unit_dirs();
    let settled = uptime() >= BOOT_SETTLE_SECS;
    live.pressed.lock().unwrap().retain(|(_, t)| t.elapsed() < PRESS_GRACE);
    for (owner, dir, port) in routes {
        let health = health_of(Path::new(&dir));
        let seen = see(port, &health);
        let had = get(&live.db.lock().unwrap(), &dir);
        let mut a = match had.clone() {
            Some(a) => a,
            // First seen answering: wanted up from now on. Never seen up:
            // not ours to start.
            None if seen == Seen::Answering => App { project_dir: dir.clone(), owner: owner.clone(), desired: "up".into(), state: "up".into(), ..Default::default() },
            None => continue,
        };
        let id = file_id(Path::new(&dir));
        let ours = live.starting.lock().unwrap().contains(&dir);
        let held_by_person = live.pressed.lock().unwrap().iter().any(|(d, _)| *d == dir);
        let is_busy = ours || held_by_person || busy.iter().any(|b| inside(b, id)) || !settled;
        let before = a.clone();
        let unit = units.iter().find(|(d, _)| inside(d, id));
        let s = step(&mut a, seen, is_busy || unit.is_some(), now());
        if let (Some((_, u)), Step::Leave, "up") = (unit, s, a.desired.as_str()) {
            a.state = "unit".into();
            a.last_error = Some(format!("kept up by systemd unit {u}"));
        }
        if s == Step::Start && live.starting.lock().unwrap().len() >= PARALLEL {
            continue; // next tick, uncounted
        }
        if s == Step::Held {
            a.last_error = Some(format!("port {port} is held by a process that does not answer {health} - not started over it"));
        }
        if had.is_none() {
            println!("multiuser: supervising {dir} (seen answering on {port})");
        }
        if a != before || had.is_none() {
            if let Err(e) = put(&live.db.lock().unwrap(), &a) {
                eprintln!("multiuser: supervisor {dir}: {e}");
            }
        }
        if s == Step::Start {
            live.starting.lock().unwrap().insert(dir.clone());
            println!("multiuser: supervisor starting {dir} (start {} of {MAX_STARTS} this window)", a.restarts);
            std::thread::spawn(move || {
                let live = LIVE.get().unwrap();
                let (ok, tail) = match run_up(live, Path::new(&dir), &owner) {
                    Ok(t) => (see(port, &health) == Seen::Answering, t),
                    Err(t) => (false, t),
                };
                let db = live.db.lock().unwrap();
                if let Some(mut a) = get(&db, &dir) {
                    // A Down pressed meanwhile stands.
                    if a.desired == "up" {
                        finished(&mut a, ok, &tail, now());
                        let _ = put(&db, &a);
                    }
                    println!("multiuser: supervisor {dir}: {}", if ok { "up".to_owned() } else { format!("{} - {}", a.state, tail.lines().last().unwrap_or("")) });
                }
                drop(db);
                live.starting.lock().unwrap().remove(&dir);
            });
        } else if s == Step::Failing && before.state != "failing" {
            println!("multiuser: supervisor {dir}: failing - {MAX_STARTS} starts in {} min, next after the window", WINDOW_SECS / 60);
        }
    }
}

/// The person pressed Up or Down on `host` (multiuser, Query::AppAction),
/// signed in as `owner`. Recorded only for a route that is theirs; any other
/// verb, or with the supervisor off, nothing.
pub fn pressed(owner: &str, host: &str, verb: &str) {
    let Some(live) = LIVE.get() else { return };
    if verb != "up" && verb != "down" {
        return;
    }
    let host = crate::server::routes::norm(host);
    let db = live.db.lock().unwrap();
    let Ok(Some(dir)) = db.query_row("SELECT project_dir FROM routes WHERE host = ?1 AND owner = ?2", params![host, owner], |r| r.get::<_, String>(0)).optional() else { return };
    if let Some(a) = press(get(&db, &dir), &dir, owner, verb) {
        if let Err(e) = put(&db, &a) {
            eprintln!("multiuser: supervisor {dir}: {e}");
        }
    }
    drop(db);
    live.pressed.lock().unwrap().push((dir, Instant::now()));
}

/// The row for `host`, when its route is `owner`'s (Query::AppSupervision).
/// None: not supervised, or not theirs.
pub fn state_for(owner: &str, host: &str) -> Option<crate::api::AppSupervision> {
    let live = LIVE.get()?;
    let db = live.db.lock().unwrap();
    let dir: String = db.query_row("SELECT project_dir FROM routes WHERE host = ?1 AND owner = ?2", params![crate::server::routes::norm(host), owner], |r| r.get(0)).optional().ok().flatten()?;
    let iso = |c: &str| -> Option<String> { db.query_row(&format!("SELECT {c} FROM apps WHERE project_dir = ?1"), params![dir], |r| r.get(0)).ok().flatten() };
    let a = get(&db, &dir)?;
    Some(crate::api::AppSupervision { desired: a.desired, state: a.state, restarts: a.restarts, last_start: iso("last_start"), last_ok: iso("last_ok"), last_error: a.last_error })
}

// ── the machine ─────────────────────────────────────────────────────────────

fn health_of(dir: &Path) -> String {
    let cdir = crate::project::dotcove::contract_dir(dir);
    let t = std::fs::read_to_string(cdir.join("app.env")).unwrap_or_default();
    crate::host::apps::read_env(&t).into_iter().find(|(k, _)| k == "APP_HEALTH").map(|(_, v)| v).filter(|v| !v.is_empty()).unwrap_or_else(|| "/".into())
}

fn see(port: u16, health: &str) -> Seen {
    if crate::host::apps::answers(port, health) {
        Seen::Answering
    } else if TcpStream::connect_timeout(&([127, 0, 0, 1], port).into(), Duration::from_millis(300)).is_ok() {
        Seen::Held
    } else {
        Seen::Silent
    }
}

/// Folders an up.sh, down.sh or a build is running in, by anyone: Cove's
/// buttons, an agent, a terminal, a unit.
fn busy_dirs() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir("/proc") else { return out };
    for e in rd.flatten() {
        if !e.file_name().to_string_lossy().bytes().all(|b| b.is_ascii_digit()) {
            continue;
        }
        let cmd = std::fs::read(e.path().join("cmdline")).unwrap_or_default();
        let hit = cmd.split(|b| *b == 0).take(2).any(|a| {
            let a = String::from_utf8_lossy(a);
            let base = a.rsplit('/').next().unwrap_or(&a).to_owned();
            matches!(base.as_str(), "up.sh" | "down.sh" | "build.sh" | "build-web.sh" | "cargo" | "rustc")
        });
        if hit {
            if let Ok(cwd) = std::fs::read_link(e.path().join("cwd")) {
                out.push(cwd);
            }
        }
    }
    out
}

/// Working directories of enabled systemd services, system and every
/// account's user units, with the unit's name.
fn unit_dirs() -> Vec<(PathBuf, String)> {
    let mut bases = vec![PathBuf::from("/etc/systemd/system")];
    if let Ok(rd) = std::fs::read_dir("/home") {
        bases.extend(rd.flatten().map(|e| e.path().join(".config/systemd/user")));
    }
    let mut out = Vec::new();
    for base in bases {
        let Ok(rd) = std::fs::read_dir(&base) else { continue };
        for wants in rd.flatten().filter(|e| e.file_name().to_string_lossy().ends_with(".wants")) {
            let Ok(units) = std::fs::read_dir(wants.path()) else { continue };
            for u in units.flatten() {
                let name = u.file_name().to_string_lossy().into_owned();
                if !name.ends_with(".service") {
                    continue;
                }
                let text = std::fs::read_to_string(u.path()).or_else(|_| std::fs::read_to_string(base.join(&name))).unwrap_or_default();
                if let Some(d) = text.lines().find_map(|l| l.trim().strip_prefix("WorkingDirectory=")) {
                    let d = d.trim().trim_start_matches(['!', '-']);
                    if d.starts_with('/') && d != "/" {
                        out.push((PathBuf::from(d), name));
                    }
                }
            }
        }
    }
    out
}

/// A folder's (device, inode): the same folder under two paths - a person's
/// ~/ndexr/src/domains is a bind mount of the owner folder, so a unit's
/// /home/ubuntu/... and a route's /home/drennanfreddy/... are one place.
fn file_id(p: &Path) -> Option<(u64, u64)> {
    use std::os::unix::fs::MetadataExt;
    std::fs::metadata(p).ok().map(|m| (m.dev(), m.ino()))
}

/// `p` is the folder `id` or inside it, by whatever path.
fn inside(p: &Path, id: Option<(u64, u64)>) -> bool {
    id.is_some() && p.ancestors().any(|a| file_id(a) == id)
}

/// (uid, gid, home, shell) of the account `name`.
fn passwd(name: &str) -> Option<(u32, u32, String, String)> {
    let c = CString::new(name).ok()?;
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = vec![0 as libc::c_char; 16 << 10];
    let mut out: *mut libc::passwd = std::ptr::null_mut();
    let rc = unsafe { libc::getpwnam_r(c.as_ptr(), &mut pw, buf.as_mut_ptr(), buf.len(), &mut out) };
    if rc != 0 || out.is_null() {
        return None;
    }
    let s = |p: *const libc::c_char| if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned() };
    Some((pw.pw_uid, pw.pw_gid, s(pw.pw_dir), s(pw.pw_shell)))
}

/// The folder by a path the account whose `home` it is can walk. A route
/// names the folder as the person sees it (/home/<person>/ndexr/src/
/// domains/<owner>/<host>, a bind mount); a run-as account (ubuntu) cannot
/// enter /home/<person>, and bash resolves a relative path through $PWD, so
/// the same folder under the account's own home is used when there is one.
fn walkable(dir: &Path, home: &str) -> PathBuf {
    let s = dir.display().to_string();
    let name = dir.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut tries: Vec<PathBuf> = Vec::new();
    if let Some((_, rest)) = s.split_once("/ndexr/src/domains/") {
        tries.push(Path::new(home).join("ndexr/src/domains").join(rest));
    }
    tries.push(Path::new(home).join("domains").join(&name));
    tries.push(Path::new(home).join(".cove/projects").join(&name));
    let id = file_id(dir);
    tries.into_iter().find(|t| id.is_some() && file_id(t) == id).unwrap_or_else(|| dir.to_path_buf())
}

/// The folder's `.cove/up.sh`, as its route's owner and as Up runs it
/// (apps.rs action): from the project's root, its variables exported, in a
/// login shell (the stack's modules). Paths go in as arguments, never into
/// the script's text. Ok/Err carry the tail of its output.
fn run_up(live: &Live, dir: &Path, owner: &str) -> Result<String, String> {
    let name = live.run_as.get(owner).cloned().unwrap_or_else(|| owner.to_owned());
    let (uid, gid, home, shell) = passwd(&name).ok_or_else(|| format!("no account {name}"))?;
    if uid < live.min_uid {
        return Err(format!("{name} is uid {uid}, below min-uid: not run"));
    }
    let cdir = crate::project::dotcove::contract_dir(dir);
    let up = cdir.join("up.sh");
    let rel = |p: &Path| p.strip_prefix(dir).map(|r| r.display().to_string()).unwrap_or_default();
    if rel(&up).is_empty() || !up.is_file() {
        return Err("no up.sh".into());
    }
    let vars = cdir.join(crate::ui::ide::settings_tab::VARS);
    let vars = if vars.is_file() { rel(&vars) } else { String::new() };
    let log_path = live.logs.join(dir.display().to_string().trim_matches('/').replace('/', "_") + ".log");
    let log = std::fs::File::create(&log_path).map_err(|e| format!("{}: {e}", log_path.display()))?;
    let cwd = walkable(dir, &home);
    let body = crate::host::runner::with_path(r#"if [ -n "$1" ]; then set -a; . "./$1"; set +a; fi; exec "./$2""#);
    let mut cmd = Command::new("/bin/bash");
    cmd.args(["-lc", &body, "cove-supervisor"]).arg(&vars).arg(rel(&up));
    cmd.env_clear()
        .env("HOME", &home)
        .env("USER", &name)
        .env("LOGNAME", &name)
        .env("SHELL", if shell.is_empty() { "/bin/bash" } else { &shell })
        .env("PATH", "/usr/local/bin:/usr/bin:/bin")
        .env("LANG", std::env::var("LANG").unwrap_or_else(|_| "C.UTF-8".into()))
        .env("TERM", "dumb")
        .env("NO_COLOR", "1")
        .env("PWD", &cwd)
        .current_dir(&cwd)
        .stdin(Stdio::null())
        .stdout(log.try_clone().map_err(|e| e.to_string())?)
        .stderr(log);
    {
        use std::os::unix::process::CommandExt;
        let cname = CString::new(name).map_err(|_| "bad name")?;
        cmd.process_group(0);
        // Groups, then gid, then uid, while still root (multiuser start_session).
        unsafe {
            cmd.pre_exec(move || {
                if libc::initgroups(cname.as_ptr(), gid as _) != 0 || libc::setgid(gid) != 0 || libc::setuid(uid) != 0 {
                    return Err(std::io::Error::last_os_error());
                }
                if libc::getuid() == 0 || libc::geteuid() == 0 {
                    return Err(std::io::Error::other("still root"));
                }
                Ok(())
            });
        }
    }
    let mut child = cmd.spawn().map_err(|e| format!("could not run up.sh: {e}"))?;
    let until = Instant::now() + UP_TIMEOUT;
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(500)),
            _ => {
                unsafe { libc::kill(-(child.id() as i32), libc::SIGTERM) };
                let _ = child.wait();
                break None;
            }
        }
    };
    let text = std::fs::read_to_string(&log_path).unwrap_or_default();
    let lines: Vec<&str> = text.lines().collect();
    let mut tail = lines[lines.len().saturating_sub(15)..].join("\n");
    if tail.len() > 2000 {
        tail = tail[tail.len() - 2000..].trim_start_matches(|c: char| !c.is_ascii()).to_owned();
    }
    match status {
        Some(s) if s.success() => Ok(tail),
        Some(s) => Err(format!("{tail}\nup.sh: {s}").trim().to_owned()),
        None => Err(format!("{tail}\nup.sh: still running after {} s, ended", UP_TIMEOUT.as_secs()).trim().to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wanted() -> App {
        App { project_dir: "/home/ann/.cove/projects/blog.example.org".into(), owner: "ann".into(), desired: "up".into(), state: "up".into(), ..Default::default() }
    }

    #[test]
    fn never_wanted_up_is_left_alone() {
        let mut a = App { desired: "down".into(), ..wanted() };
        assert_eq!(step(&mut a, Seen::Silent, false, 1000), Step::Leave);
        assert_eq!(a.restarts, 0);
        assert_eq!(step(&mut a, Seen::Answering, false, 1000), Step::Leave);
    }

    #[test]
    fn five_starts_a_window_then_failing_then_again() {
        let mut a = wanted();
        let t0 = 10_000;
        for i in 1..=MAX_STARTS {
            assert_eq!(step(&mut a, Seen::Silent, false, t0 + 20 * i as u64), Step::Start, "start {i}");
            assert_eq!(a.restarts, i);
            finished(&mut a, false, "up: the app exited", t0 + 20 * i as u64 + 5);
        }
        assert_eq!(a.state, "failing");
        assert_eq!(a.last_error.as_deref(), Some("up: the app exited"));
        assert_eq!(step(&mut a, Seen::Silent, false, t0 + 200), Step::Failing);
        assert_eq!(step(&mut a, Seen::Silent, false, t0 + 20 + WINDOW_SECS - 1), Step::Failing);
        // The window that began with the first start is over: a new budget.
        assert_eq!(step(&mut a, Seen::Silent, false, t0 + 20 + WINDOW_SECS), Step::Start);
        assert_eq!((a.restarts, a.window_started), (1, Some(t0 + 20 + WINDOW_SECS)));
    }

    #[test]
    fn answering_clears_the_error_busy_and_held_are_never_started() {
        let mut a = wanted();
        assert_eq!(step(&mut a, Seen::Silent, true, 50), Step::Leave);
        assert_eq!(a.restarts, 0);
        assert_eq!(step(&mut a, Seen::Held, false, 60), Step::Held);
        assert_eq!((a.state.as_str(), a.restarts), ("held", 0));
        a.last_error = Some("x".into());
        assert_eq!(step(&mut a, Seen::Answering, false, 70), Step::Fine);
        assert_eq!((a.state.as_str(), a.last_ok, a.last_error.as_deref()), ("up", Some(70), None));
    }

    #[test]
    fn up_and_down_presses() {
        let mut a = wanted();
        for t in 0..MAX_STARTS as u64 {
            step(&mut a, Seen::Silent, false, t);
        }
        assert_eq!(step(&mut a, Seen::Silent, false, 10), Step::Failing);
        // Down: left down, however often it is looked at.
        let mut a = press(Some(a), &wanted().project_dir, "ann", "down").unwrap();
        assert_eq!((a.desired.as_str(), a.state.as_str()), ("down", "down"));
        assert_eq!(step(&mut a, Seen::Silent, false, 20), Step::Leave);
        // Up: wanted again, with a fresh budget, inside the old window.
        let mut a = press(Some(a), &wanted().project_dir, "ann", "up").unwrap();
        assert_eq!(step(&mut a, Seen::Silent, false, 30), Step::Start);
        assert_eq!(a.restarts, 1);
        assert!(press(None, "/x", "ann", "build").is_none());
        // Up on an app never seen: supervised from now.
        assert_eq!(press(None, "/x", "ann", "up").unwrap().desired, "up");
    }

    #[test]
    fn rows_round_trip_and_follow_routes() {
        let p = std::env::temp_dir().join(format!("cove-sup-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        let c = open(&p).unwrap();
        let mut a = wanted();
        step(&mut a, Seen::Silent, false, 1_764_600_000);
        finished(&mut a, false, "boom", 1_764_600_005);
        put(&c, &a).unwrap();
        assert_eq!(get(&c, &a.project_dir), Some(a.clone()));
        let iso: String = c.query_row("SELECT window_started FROM apps", [], |r| r.get(0)).unwrap();
        assert_eq!(iso, "2025-12-01T14:40:00Z");
        assert!(c.execute("UPDATE apps SET desired = 'maybe'", []).is_err());
        let r = |h: &str, d: &str, p: u16| crate::server::routes::Route { host: h.into(), owner: "ann".into(), project_dir: d.into(), port: p, ..Default::default() };
        crate::server::routes::set_manual(&c, "example.org", &r("blog.example.org", &a.project_dir, 8840)).unwrap();
        crate::server::routes::set_manual(&c, "example.org", &r("www.blog.example.org", &a.project_dir, 8840)).unwrap();
        crate::server::routes::set_manual(&c, "other.net", &r("x.other.net", "/home/ann/x", 8841)).unwrap();
        // A domain host is kept up; the module it serves (port 0) is not an app.
        c.execute("INSERT INTO routes(host, owner, project_dir, port, public, source, updated_at, kind) VALUES ('other.net@ann', 'ann', '/var/lib/cove/hosts/ann/other.net', 8999, 0, 'scan', 't', 'app')", []).unwrap();
        c.execute("INSERT INTO routes(host, owner, project_dir, port, public, source, updated_at, kind, via) VALUES ('site.example.org', 'ann', '/home/ann/site', 0, 0, 'scan', 't', 'module', 'other.net@ann')", []).unwrap();
        let mut got = routed(&c, "example.org");
        got.sort();
        assert_eq!(got, vec![("ann".to_owned(), a.project_dir.clone(), 8840), ("ann".to_owned(), "/var/lib/cove/hosts/ann/other.net".to_owned(), 8999)]);
        let _ = std::fs::remove_file(&p);
    }
}

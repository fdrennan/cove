//! Several versions of one project running at once, each at its own name, and
//! promotion that never answers 502 (docs/replace-ndexr-repo.md step 3;
//! operator 2026-12-01: "number of versions of an app you can run
//! simultaneously").
//!
//! **Names.** The box's wildcard (`*.<domain>`, DNS and on-demand TLS) covers
//! one label, so a version of project `<label>.<domain>` is served at
//! `<label>--<ver>.<domain>`: `<ver>` is the commit's first 7 hex characters,
//! and `dev` is the working copy. `<label>.<domain>` serves the promoted one.
//! A project more than one label under the domain has no versions: its
//! version names would have no certificate.
//!
//! **Nothing changes for anyone who never promotes.** Until something is
//! promoted, `<label>.<domain>` is the scan's row (routes.rs) to the working
//! copy's APP_PORT, as before. The first promotion writes two `manual` rows
//! in one transaction: `<label>.<domain>` to the version's port, and
//! `<label>--dev.<domain>` to the working copy. A manual row has the name's
//! one row (routes.host is the key), so it overrides the scan by
//! construction; promoting `dev` turns the row back into the scan's and drops
//! the dev name.
//!
//! **A version** is a commit of the project, as Versions lists them (host.rs
//! versions_at). Running one lays that commit out at
//! `$COVE_STATE_DIR/versions/<owner>/<label>/<ver>/` with `git archive`, as
//! the account that owns the project, sets its `.cove/app.env` APP_PORT to a
//! port of its own (host.rs free_app_port_except), builds it with its
//! build.sh, and starts it with its up.sh. An export rather than a `git
//! worktree`: a worktree writes into the project's repository (owned by the
//! autosave service's account, and listed in the person's own `git worktree
//! list`); an export changes nothing there. APP_PORT goes into the copy's
//! app.env rather than up.sh's environment because every starter's run.sh,
//! and each project's own copy of it, sources app.env again.
//!
//! **Promote** starts the version (or reuses it), waits until APP_HEALTH
//! answers, then switches the name in one SQLite write. Every request reads
//! its route afresh (routes.rs find), so requests after the write go to the
//! new port and requests already in flight finish on the old one. The
//! previous version drains: it keeps running for `COVE_VERSION_DRAIN`
//! seconds (60) and is then stopped by `tick`, unless pinned. Draining is a
//! row (`state='draining', drain_until`), not a timer in memory, so a server
//! restart (every release) loses none. A version that does not answer is
//! stopped and the name never moves. Rollback is promoting the previous
//! version: instant while it is still draining.
//!
//! **Limit:** `COVE_MAX_VERSIONS` (3) running versions per project, the
//! working copy not counted; one more is refused with the reason.
//!
//! Rows live beside the routes, in routes.db:
//!
//!   versions(host, ver, sha, owner, project_dir, dir, port, health, state,
//!            promoted, pinned, drain_until, note, updated_at)
//!
//! and, when the app supervisor's `apps` table is there (step 2), each
//! running version is a row in it (desired up), so a crash or a reboot brings
//! it back.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};

use crate::server::routes::{self, Route};

/// The working copy's version name.
pub const DEV: &str = "dev";

/// A running (or starting, draining, failed) version: one row.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Ver {
    /// The project's name, `<label>.<domain>`.
    pub host: String,
    /// The commit's first 7 hex characters: the name in `<label>--<ver>`.
    pub ver: String,
    pub sha: String,
    pub owner: String,
    /// The working copy, which the version was taken from.
    pub project_dir: String,
    /// Where the version is laid out.
    pub dir: String,
    pub port: u16,
    /// APP_HEALTH, the path that answers 200 when the app is up.
    pub health: String,
    /// starting | up | draining | failed
    pub state: String,
    pub promoted: bool,
    pub pinned: bool,
    /// Unix seconds when a draining version is stopped.
    pub drain_until: i64,
    pub note: String,
}

/// The working copy behind a name.
#[derive(Clone, Debug, PartialEq)]
pub struct Project {
    pub host: String,
    pub owner: String,
    pub dir: String,
    pub port: u16,
    pub public: bool,
    /// Who may open it (auth/access.rs): every name of the project keeps it.
    pub access: crate::server::auth::access::Access,
    pub health: String,
}

/// How many, how long.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Running versions per project, the working copy not counted.
    pub max: usize,
    /// How long the version a promotion replaced keeps serving what it had.
    pub drain: Duration,
    /// How long a version has to answer APP_HEALTH before promotion gives up.
    pub health_wait: Duration,
}

impl Limits {
    /// COVE_MAX_VERSIONS (3), COVE_VERSION_DRAIN seconds (60),
    /// COVE_VERSION_HEALTH_WAIT seconds (120), from multiuser.env.
    pub fn from_env() -> Limits {
        let n = |k: &str, d: u64| std::env::var(k).ok().and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(d);
        Limits { max: n("COVE_MAX_VERSIONS", 3) as usize, drain: Duration::from_secs(n("COVE_VERSION_DRAIN", 60)), health_wait: Duration::from_secs(n("COVE_VERSION_HEALTH_WAIT", 120)) }
    }
}

// ── names ───────────────────────────────────────────────────────────────────

/// The one label of `host` under `domain`: `blog` of `blog.example.org`.
/// The domain itself, and a name deeper than one label, have none.
pub fn label_of(host: &str, domain: &str) -> Result<String, String> {
    let (h, d) = (routes::norm(host), routes::norm(domain));
    let label = h.strip_suffix(&format!(".{d}")).filter(|l| !l.is_empty() && !d.is_empty()).ok_or_else(|| format!("{h} is not a name under {d}"))?;
    if label.contains('.') {
        return Err(format!("{h} is more than one label under {d}: the wildcard *.{d} covers one, so its versions would have no certificate"));
    }
    Ok(label.to_owned())
}

/// `<label>--<ver>.<domain>`, the name version `ver` of `host` answers at.
pub fn version_name(host: &str, domain: &str, ver: &str) -> Result<String, String> {
    let label = label_of(host, domain)?;
    let l = format!("{label}--{ver}");
    if l.len() > 63 {
        return Err(format!("{l}: longer than a name's 63 characters - the project's name is too long for versions"));
    }
    // RFC 5891: "--" in the third and fourth places marks an international
    // name (xn--); certificate authorities refuse any other such label.
    if l.as_bytes().get(2..4) == Some(b"--") {
        return Err(format!("{l}: \"--\" in the third and fourth places reads as an international name (xn--), which certificates refuse (a two-letter project has no versions)"));
    }
    Ok(format!("{l}.{}", routes::norm(domain)))
}

/// A version as asked for: `dev`, or a commit (7 to 40 hex characters).
pub fn ver_ok(v: &str) -> bool {
    v == DEV || ((7..=40).contains(&v.len()) && v.chars().all(|c| c.is_ascii_hexdigit()))
}

/// A commit's version name: its first 7 hex characters.
pub fn ver_of(sha: &str) -> String {
    sha.chars().take(7).collect::<String>().to_ascii_lowercase()
}

// ── the table ───────────────────────────────────────────────────────────────

/// routes.db with the versions table, made if new.
pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    let c = routes::open(path)?;
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS versions(
            host TEXT NOT NULL,
            ver TEXT NOT NULL,
            sha TEXT NOT NULL,
            owner TEXT NOT NULL,
            project_dir TEXT NOT NULL,
            dir TEXT NOT NULL,
            port INTEGER NOT NULL,
            health TEXT NOT NULL DEFAULT '/',
            state TEXT NOT NULL CHECK(state IN ('starting','up','draining','failed')),
            promoted INTEGER NOT NULL DEFAULT 0,
            pinned INTEGER NOT NULL DEFAULT 0,
            drain_until INTEGER NOT NULL DEFAULT 0,
            note TEXT NOT NULL DEFAULT '',
            updated_at TEXT NOT NULL,
            PRIMARY KEY(host, ver)
        );
        CREATE UNIQUE INDEX IF NOT EXISTS versions_one_promoted ON versions(host) WHERE promoted = 1;",
    )?;
    Ok(c)
}

const COLS: &str = "host, ver, sha, owner, project_dir, dir, port, health, state, promoted, pinned, drain_until, note";

fn from_row(r: &rusqlite::Row) -> rusqlite::Result<Ver> {
    Ok(Ver {
        host: r.get(0)?,
        ver: r.get(1)?,
        sha: r.get(2)?,
        owner: r.get(3)?,
        project_dir: r.get(4)?,
        dir: r.get(5)?,
        port: r.get::<_, i64>(6)? as u16,
        health: r.get(7)?,
        state: r.get(8)?,
        promoted: r.get::<_, i64>(9)? != 0,
        pinned: r.get::<_, i64>(10)? != 0,
        drain_until: r.get(11)?,
        note: r.get(12)?,
    })
}

/// Every version row of `host`, newest promoted first then by name.
pub fn list(c: &Connection, host: &str) -> Vec<Ver> {
    let Ok(mut st) = c.prepare(&format!("SELECT {COLS} FROM versions WHERE host = ?1 ORDER BY promoted DESC, ver")) else { return Vec::new() };
    st.query_map(params![routes::norm(host)], from_row).map(|it| it.flatten().collect()).unwrap_or_default()
}

pub fn get(c: &Connection, host: &str, ver: &str) -> Option<Ver> {
    c.query_row(&format!("SELECT {COLS} FROM versions WHERE host = ?1 AND ver = ?2"), params![routes::norm(host), ver], from_row).optional().ok().flatten()
}

/// The version `host` serves, if one is promoted.
pub fn promoted(c: &Connection, host: &str) -> Option<Ver> {
    c.query_row(&format!("SELECT {COLS} FROM versions WHERE host = ?1 AND promoted = 1"), params![routes::norm(host)], from_row).optional().ok().flatten()
}

/// A name's route row and who wrote it ('scan' | 'manual'). Only an app on
/// a port of its own (kind 'app'): a module is served by its domain's Shiny
/// host and has no versions of its own.
fn route_row(c: &Connection, host: &str) -> Option<(Route, String)> {
    c.query_row("SELECT host, owner, project_dir, port, public, source, access FROM routes WHERE host = ?1 AND kind = 'app'", params![routes::norm(host)], |r| {
        let access = r.get::<_, Option<String>>(6)?.and_then(|a| crate::server::auth::access::Access::parse(&a)).unwrap_or_default();
        Ok((Route { host: r.get(0)?, owner: r.get(1)?, project_dir: r.get(2)?, port: r.get::<_, i64>(3)? as u16, public: r.get::<_, i64>(4)? != 0, access, via: String::new() }, r.get::<_, String>(5)?))
    })
    .optional()
    .ok()
    .flatten()
}

/// APP_HEALTH in a project's app.env, `/` when it names none.
fn health_of(dir: &str) -> String {
    let env = std::fs::read_to_string(crate::project::dotcove::contract_dir(Path::new(dir)).join("app.env")).unwrap_or_default();
    crate::host::apps::read_env(&env).into_iter().find(|(k, _)| k == "APP_HEALTH").map(|(_, v)| v).filter(|v| v.starts_with('/')).unwrap_or_else(|| "/".into())
}

/// The working copy behind `host`: the name's own (scan) row until something
/// is promoted, then the dev name's.
pub fn project(c: &Connection, domain: &str, host: &str) -> Result<Project, String> {
    let host = routes::norm(host);
    label_of(&host, domain)?;
    let at = if promoted(c, &host).is_some() { version_name(&host, domain, DEV)? } else { host.clone() };
    let (r, _) = route_row(c, &at).ok_or_else(|| format!("no project answers at {host} (only a project with APP_KIND=port and an APP_PORT is routed)"))?;
    Ok(Project { health: health_of(&r.project_dir), host, access: r.level(), owner: r.owner, dir: r.project_dir, port: r.port, public: r.public })
}

impl Project {
    /// A route for one of the project's names: its owner and access, `dir`
    /// serving on `port`.
    fn route(&self, host: &str, dir: &str, port: u16) -> Route {
        Route { host: host.to_owned(), owner: self.owner.clone(), project_dir: dir.to_owned(), port, public: self.public, access: self.access, via: String::new() }
    }
}

/// Running versions of `host` (the limit counts these).
fn running(c: &Connection, host: &str) -> usize {
    c.query_row("SELECT count(*) FROM versions WHERE host = ?1 AND state IN ('starting','up','draining')", params![host], |r| r.get::<_, i64>(0)).unwrap_or(0) as usize
}

fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

// ── what runs them ──────────────────────────────────────────────────────────

/// The machine side, apart so the state machine is tested without processes.
pub trait Runner {
    /// The full commit `rev` names in the project.
    fn resolve(&self, project_dir: &str, rev: &str) -> Result<String, String>;
    /// A port no app holds, passing over `also`.
    fn free_port(&self, also: &[u16]) -> Result<u16, String>;
    /// The commit laid out at `v.dir`, its APP_PORT `v.port`, built.
    /// Returns its APP_HEALTH.
    fn lay_out(&self, v: &Ver) -> Result<String, String>;
    /// Started with its up.sh.
    fn up(&self, v: &Ver) -> Result<(), String>;
    /// GET 127.0.0.1:port/health answers 200.
    fn healthy(&self, port: u16, health: &str) -> bool;
    /// Stopped with its down.sh.
    fn down(&self, v: &Ver);
    /// Its folder gone.
    fn remove(&self, v: &Ver);
    /// Waits `d` (tests wait for nothing).
    fn sleep(&self, d: Duration) {
        std::thread::sleep(d)
    }
}

/// Until `port` answers, or `wait` is up: polled each second.
fn wait_healthy(run: &dyn Runner, port: u16, health: &str, wait: Duration) -> bool {
    let tries = wait.as_secs().max(1);
    for i in 0..tries {
        if run.healthy(port, health) {
            return true;
        }
        if i + 1 < tries {
            run.sleep(Duration::from_secs(1));
        }
    }
    false
}

/// The supervisor's (step 2, supervisor.rs) `apps` row for a running
/// version, when its table is there: desired up while it runs, so a crash or
/// a reboot brings it back; desired down before it is stopped, so the
/// supervisor never starts what a drain or Stop just ended (it reads the
/// row afresh before each start).
fn supervise(c: &Connection, v: &Ver, up: bool) {
    let has = c.query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'apps'", [], |_| Ok(())).optional().ok().flatten().is_some();
    if !has {
        return;
    }
    let r = if up {
        c.execute(
            "INSERT INTO apps(project_dir, owner, desired) VALUES (?1, ?2, 'up') ON CONFLICT(project_dir) DO UPDATE SET desired = 'up'",
            params![v.dir, v.owner],
        )
    } else {
        // Down, not deleted: a row the supervisor no longer had would be
        // adopted again ("first seen answering") while down.sh runs.
        c.execute(
            "INSERT INTO apps(project_dir, owner, desired) VALUES (?1, ?2, 'down') ON CONFLICT(project_dir) DO UPDATE SET desired = 'down'",
            params![v.dir, v.owner],
        )
    };
    if let Err(e) = r {
        eprintln!("multiuser: versions: the supervisor's row for {}: {e}", v.dir);
    }
}

// ── the state machine ───────────────────────────────────────────────────────

/// Run version `rev` of `host` beside what is there: laid out, built,
/// started, answering, then reachable at its own name. Already running is
/// success. Refused past the limit, for a name another project has, and for
/// a project with no versions (`version_name`). `root` is where versions are
/// laid out. Slow (a build): holds no lock while it works.
pub fn start(c: &mut Connection, run: &dyn Runner, lim: &Limits, domain: &str, root: &Path, host: &str, rev: &str) -> Result<Ver, String> {
    if !ver_ok(rev) || rev == DEV {
        return Err(format!("{rev}: not a version (a commit's sha)"));
    }
    let p = project(c, domain, host)?;
    let sha = run.resolve(&p.dir, rev)?;
    let ver = ver_of(&sha);
    let name = version_name(&p.host, domain, &ver)?;
    if let Some(v) = get(c, &p.host, &ver) {
        if v.state != "failed" {
            return Ok(v);
        }
        c.execute("DELETE FROM versions WHERE host = ?1 AND ver = ?2", params![p.host, ver]).map_err(|e| e.to_string())?;
    }
    if let Some((r, _)) = route_row(c, &name) {
        return Err(format!("{name} is already {}'s project ({}); this version cannot have that name", r.owner, r.project_dir));
    }
    let label = label_of(&p.host, domain)?;
    let dir = root.join(&p.owner).join(&label).join(&ver).display().to_string();
    let v = {
        let tx = c.transaction().map_err(|e| e.to_string())?;
        let n = running(&tx, &p.host);
        if n >= lim.max {
            return Err(format!("{} already runs {n} versions, the most it may (COVE_MAX_VERSIONS={}); stop one first", p.host, lim.max));
        }
        let mut also: Vec<u16> = {
            let mut st = tx.prepare("SELECT port FROM versions UNION SELECT port FROM routes").map_err(|e| e.to_string())?;
            let ports = st.query_map([], |r| r.get::<_, i64>(0)).map_err(|e| e.to_string())?.flatten().map(|p| p as u16).collect();
            ports
        };
        also.push(p.port);
        let port = run.free_port(&also)?;
        let v = Ver { host: p.host.clone(), ver, sha, owner: p.owner.clone(), project_dir: p.dir.clone(), dir, port, health: p.health.clone(), state: "starting".into(), ..Default::default() };
        tx.execute(
            "INSERT INTO versions(host, ver, sha, owner, project_dir, dir, port, health, state, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'starting', strftime('%Y-%m-%dT%H:%M:%SZ','now'))",
            params![v.host, v.ver, v.sha, v.owner, v.project_dir, v.dir, v.port, v.health],
        )
        .map_err(|e| if e.to_string().contains("UNIQUE") { format!("{name} is already starting") } else { e.to_string() })?;
        tx.commit().map_err(|e| e.to_string())?;
        v
    };
    let mut v = v;
    let done = run.lay_out(&v).and_then(|health| {
        v.health = health;
        run.up(&v)
    });
    let done = done.and_then(|_| if wait_healthy(run, v.port, &v.health, lim.health_wait) { Ok(()) } else { Err(format!("{name} did not answer {} on port {} within {} s", v.health, v.port, lim.health_wait.as_secs())) });
    match done {
        Ok(()) => {
            let tx = c.transaction().map_err(|e| e.to_string())?;
            tx.execute("UPDATE versions SET state = 'up', health = ?3, note = '', updated_at = strftime('%Y-%m-%dT%H:%M:%SZ','now') WHERE host = ?1 AND ver = ?2", params![v.host, v.ver, v.health]).map_err(|e| e.to_string())?;
            routes::set_manual(&tx, domain, &p.route(&name, &v.dir, v.port))?;
            tx.commit().map_err(|e| e.to_string())?;
            v.state = "up".into();
            supervise(c, &v, true);
            Ok(v)
        }
        Err(e) => {
            run.down(&v);
            run.remove(&v);
            let _ = c.execute("UPDATE versions SET state = 'failed', note = ?3, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ','now') WHERE host = ?1 AND ver = ?2", params![v.host, v.ver, e]);
            Err(e)
        }
    }
}

/// A version stopped and forgotten: the supervisor told first (desired
/// down), then its name (no new request goes there), then its process, its
/// folder and its row.
fn stop_row(c: &Connection, run: &dyn Runner, domain: &str, v: &Ver) {
    supervise(c, v, false);
    if let Ok(name) = version_name(&v.host, domain, &v.ver) {
        let _ = c.execute("DELETE FROM routes WHERE host = ?1 AND source = 'manual'", params![name]);
    }
    run.down(v);
    run.remove(v);
    let _ = c.execute("DELETE FROM versions WHERE host = ?1 AND ver = ?2", params![v.host, v.ver]);
}

/// Stop version `ver` of `host`. The promoted one is refused: promote
/// another (or dev) first, so the name always has something answering.
pub fn stop(c: &Connection, run: &dyn Runner, domain: &str, host: &str, ver: &str) -> Result<String, String> {
    let host = routes::norm(host);
    let v = get(c, &host, &ver_of(ver)).ok_or_else(|| format!("{host} runs no version {ver}"))?;
    if v.promoted {
        return Err(format!("{host} serves {}: promote another version (or dev) before stopping it", v.ver));
    }
    stop_row(c, run, domain, &v);
    Ok(format!("stopped {}", v.ver))
}

/// Keep a version running after it is replaced (pinned), or let it drain.
pub fn pin(c: &Connection, host: &str, ver: &str, on: bool) -> Result<String, String> {
    let host = routes::norm(host);
    let n = c
        .execute(
            "UPDATE versions SET pinned = ?3, state = CASE WHEN ?3 = 1 AND state = 'draining' THEN 'up' ELSE state END, drain_until = CASE WHEN ?3 = 1 THEN 0 ELSE drain_until END WHERE host = ?1 AND ver = ?2",
            params![host, ver_of(ver), on as i64],
        )
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err(format!("{host} runs no version {ver}"));
    }
    Ok(format!("{} {}", ver_of(ver), if on { "pinned: it keeps running when replaced" } else { "unpinned" }))
}

/// The promoted row made the previous one: draining until `now + drain`,
/// or kept up when pinned.
fn demote(tx: &Connection, v: &Ver, now: i64, drain: Duration) -> rusqlite::Result<usize> {
    tx.execute(
        "UPDATE versions SET promoted = 0, state = CASE WHEN pinned = 1 THEN 'up' ELSE 'draining' END,
             drain_until = CASE WHEN pinned = 1 THEN 0 ELSE ?3 END, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ','now')
         WHERE host = ?1 AND ver = ?2",
        params![v.host, v.ver, now + drain.as_secs() as i64],
    )
}

/// `host` serves version `ver` (a sha, or `dev` for the working copy): started
/// if it is not running, waited on until it answers, then the name switched
/// in one write. The version it replaces drains (`tick` stops it later). A
/// version that does not answer is stopped and the name stays where it was.
pub fn promote(c: &mut Connection, run: &dyn Runner, lim: &Limits, domain: &str, root: &Path, host: &str, ver: &str, now: i64) -> Result<String, String> {
    if !ver_ok(ver) {
        return Err(format!("{ver}: not a version (a commit's sha, or dev)"));
    }
    let p = project(c, domain, host)?;
    let dev_name = version_name(&p.host, domain, DEV)?;
    let current = promoted(c, &p.host);
    if ver == DEV {
        let Some(cur) = current else { return Ok(format!("{} already serves the working copy", p.host)) };
        if !wait_healthy(run, p.port, &p.health, lim.health_wait) {
            return Err(format!("the working copy does not answer {} on port {} (start it with Up first); {} still serves {}", p.health, p.port, p.host, cur.ver));
        }
        let tx = c.transaction().map_err(|e| e.to_string())?;
        demote(&tx, &cur, now, lim.drain).map_err(|e| e.to_string())?;
        // Back to the scan's row, as it was before anything was promoted: the
        // scan keeps it current from app.env again.
        tx.execute(
            "UPDATE routes SET source = 'scan', owner = ?2, project_dir = ?3, port = ?4, public = ?5, access = ?6, kind = 'app', via = NULL,
                 updated_at = strftime('%Y-%m-%dT%H:%M:%SZ','now') WHERE host = ?1",
            params![p.host, p.owner, p.dir, p.port, p.public as i64, p.access.as_str()],
        )
        .map_err(|e| e.to_string())?;
        tx.execute("DELETE FROM routes WHERE host = ?1 AND source = 'manual'", params![dev_name]).map_err(|e| e.to_string())?;
        tx.commit().map_err(|e| e.to_string())?;
        return Ok(format!("{} serves the working copy again; {} drains for {} s", p.host, cur.ver, if cur.pinned { 0 } else { lim.drain.as_secs() }));
    }
    let want = run.resolve(&p.dir, ver).map(|s| ver_of(&s)).unwrap_or_else(|_| ver_of(ver));
    if current.as_ref().is_some_and(|c| c.ver == want) {
        return Ok(format!("{} already serves {want}", p.host));
    }
    let was_running = get(c, &p.host, &want).is_some_and(|v| v.state == "up" || v.state == "draining");
    let v = match get(c, &p.host, &want).filter(|_| was_running) {
        Some(v) => v,
        None => start(c, run, lim, domain, root, &p.host, ver)?,
    };
    if !wait_healthy(run, v.port, &v.health, lim.health_wait) {
        let why = format!("{} did not answer {} on port {} within {} s; {} still serves {}", v.ver, v.health, v.port, lim.health_wait.as_secs(), p.host, current.as_ref().map_or(DEV, |c| c.ver.as_str()));
        if !v.pinned {
            stop_row(c, run, domain, &v);
        }
        return Err(why);
    }
    let tx = c.transaction().map_err(|e| e.to_string())?;
    match &current {
        Some(cur) => {
            demote(&tx, cur, now, lim.drain).map_err(|e| e.to_string())?;
        }
        // The first promotion: the working copy keeps a name of its own.
        None => routes::set_manual(&tx, domain, &p.route(&dev_name, &p.dir, p.port))?,
    }
    tx.execute("UPDATE versions SET promoted = 1, state = 'up', drain_until = 0, updated_at = strftime('%Y-%m-%dT%H:%M:%SZ','now') WHERE host = ?1 AND ver = ?2", params![v.host, v.ver]).map_err(|e| e.to_string())?;
    routes::set_manual(&tx, domain, &p.route(&p.host, &v.dir, v.port))?;
    tx.commit().map_err(|e| e.to_string())?;
    let was = match &current {
        Some(cur) if cur.pinned => format!("; {} keeps running (pinned)", cur.ver),
        Some(cur) => format!("; {} drains for {} s", cur.ver, lim.drain.as_secs()),
        None => format!("; the working copy is at {dev_name}"),
    };
    Ok(format!("{} serves {}{was}", p.host, v.ver))
}

/// What is due: versions whose drain is over are stopped, and versions of a
/// project whose working copy has gone. Returns what was stopped.
pub fn tick(c: &Connection, run: &dyn Runner, domain: &str, now: i64) -> Vec<String> {
    let due: Vec<Ver> = c
        // A start that has said nothing for an hour died with the server
        // that ran it: it would hold a place under the limit for ever.
        .prepare(&format!(
            "SELECT {COLS} FROM versions WHERE (state = 'draining' AND promoted = 0 AND pinned = 0 AND drain_until <= ?1)
                OR (state = 'starting' AND updated_at < strftime('%Y-%m-%dT%H:%M:%SZ', ?1 - 3600, 'unixepoch'))"
        ))
        .and_then(|mut st| st.query_map(params![now], from_row).map(|it| it.flatten().collect()))
        .unwrap_or_default();
    let gone: Vec<Ver> = c
        .prepare(&format!("SELECT {COLS} FROM versions WHERE state != 'starting'"))
        .and_then(|mut st| st.query_map([], from_row).map(|it| it.flatten().collect::<Vec<_>>()))
        .unwrap_or_default()
        .into_iter()
        .filter(|v| !Path::new(&v.project_dir).is_dir() && !due.iter().any(|d| d.host == v.host && d.ver == v.ver))
        .collect();
    let mut said = Vec::new();
    for v in due.iter().chain(gone.iter()) {
        if v.promoted {
            // The name points at it: move it back to nothing would 404 the
            // name; the project is gone, so its rows go with it.
            if let Ok(name) = version_name(&v.host, domain, DEV) {
                let _ = c.execute("DELETE FROM routes WHERE host = ?1 AND source = 'manual'", params![name]);
            }
            let _ = c.execute("DELETE FROM routes WHERE host = ?1 AND source = 'manual'", params![v.host]);
        }
        stop_row(c, run, domain, v);
        said.push(format!("{} {}", v.host, v.ver));
    }
    said
}

/// What `host` looks like, for the API.
pub fn view(c: &Connection, lim: &Limits, domain: &str, host: &str, said: &str, now: i64) -> crate::api::AppVersions {
    let host = routes::norm(host);
    let rows = list(c, &host);
    let serving = rows.iter().find(|v| v.promoted).map_or_else(|| DEV.to_owned(), |v| v.ver.clone());
    crate::api::AppVersions {
        dev_name: if serving == DEV { String::new() } else { version_name(&host, domain, DEV).unwrap_or_default() },
        serving,
        max: lim.max,
        running: rows
            .into_iter()
            .map(|v| crate::api::RunningVersion {
                name: version_name(&v.host, domain, &v.ver).unwrap_or_default(),
                drain_left: if v.state == "draining" { (v.drain_until - now).max(0) } else { 0 },
                ver: v.ver,
                sha: v.sha,
                port: v.port,
                state: v.state,
                promoted: v.promoted,
                pinned: v.pinned,
                note: v.note,
            })
            .collect(),
        said: said.to_owned(),
        host,
    }
}

// ── on this machine ─────────────────────────────────────────────────────────

/// Where versions are laid out: $COVE_STATE_DIR/versions.
pub fn root_dir() -> PathBuf {
    PathBuf::from(std::env::var("COVE_STATE_DIR").unwrap_or_else(|_| "/var/lib/cove".into())).join("versions")
}

/// Everything as the account that owns the project's folder, never as root:
/// git's filters, the build and the app are that person's.
pub struct System;

struct Who {
    name: String,
    uid: u32,
    home: String,
}

/// Who owns `dir`.
fn owner_of(dir: &str) -> Result<Who, String> {
    use std::os::unix::fs::MetadataExt;
    let uid = std::fs::metadata(dir).map_err(|e| format!("{dir}: {e}"))?.uid();
    if uid == 0 {
        return Err(format!("{dir} belongs to root; versions run as the project's owner"));
    }
    let mut pw: libc::passwd = unsafe { std::mem::zeroed() };
    let mut buf = vec![0 as libc::c_char; 16 << 10];
    let mut out: *mut libc::passwd = std::ptr::null_mut();
    let rc = unsafe { libc::getpwuid_r(uid, &mut pw, buf.as_mut_ptr(), buf.len(), &mut out) };
    if rc != 0 || out.is_null() {
        return Err(format!("no account has uid {uid}"));
    }
    let s = |p: *const libc::c_char| unsafe { std::ffi::CStr::from_ptr(p) }.to_string_lossy().into_owned();
    Ok(Who { name: s(pw.pw_name), uid, home: s(pw.pw_dir) })
}

/// `script` run by bash as `who`, with `args` as $1.., from a clean
/// environment (as deploy-app.sh does). Its output, or its last lines.
fn as_owner(who: &Who, script: &str, args: &[&str]) -> Result<String, String> {
    let mut cmd = std::process::Command::new("runuser");
    cmd.args(["-u", &who.name, "--", "env", "-i"])
        .arg(format!("HOME={}", who.home))
        .arg(format!("USER={}", who.name))
        .arg(format!("LOGNAME={}", who.name))
        .args(["LANG=C.UTF-8", "PATH=/usr/local/bin:/usr/bin:/bin", "bash", "-c", script, "cove-version"])
        .args(args)
        .current_dir("/")
        .stdin(std::process::Stdio::null());
    if unsafe { libc::geteuid() } != 0 {
        return Err("versions are run by cove multiuser, as root".into());
    }
    let out = cmd.output().map_err(|e| format!("runuser: {e}"))?;
    let text = String::from_utf8_lossy(&out.stdout).into_owned();
    if out.status.success() {
        Ok(text)
    } else {
        let all = format!("{text}{}", String::from_utf8_lossy(&out.stderr));
        let tail: Vec<&str> = all.lines().filter(|l| !l.trim().is_empty()).collect();
        Err(tail[tail.len().saturating_sub(6)..].join("\n"))
    }
}

/// The version's contract folder: `.cove/` or, in the old layout, its root.
const CONTRACT: &str = r#"c="$1/.cove"; [ -f "$c/app.env" ] || c="$1""#;

impl Runner for System {
    fn resolve(&self, project_dir: &str, rev: &str) -> Result<String, String> {
        let who = owner_of(project_dir)?;
        let out = as_owner(&who, r#"git -c safe.directory='*' -C "$1" rev-parse --verify --quiet "$2^{commit}" || { echo "no version $2 in $1" >&2; exit 1; }"#, &[project_dir, rev])?;
        let sha = out.trim().to_owned();
        if sha.len() == 40 && sha.chars().all(|c| c.is_ascii_hexdigit()) {
            Ok(sha)
        } else {
            Err(format!("git named {rev} oddly: {sha}"))
        }
    }

    fn free_port(&self, also: &[u16]) -> Result<u16, String> {
        crate::host::free_app_port_except(also)
    }

    fn lay_out(&self, v: &Ver) -> Result<String, String> {
        let who = owner_of(&v.project_dir)?;
        // $COVE_STATE_DIR/versions/<owner>/ is the account's, made by root;
        // everything under it is made by the account.
        let mine = Path::new(&v.dir).ancestors().nth(2).ok_or("no folder for the version")?.to_path_buf();
        std::fs::create_dir_all(mine.parent().ok_or("no folder")?).map_err(|e| e.to_string())?;
        match std::fs::create_dir(&mine) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(format!("{}: {e}", mine.display())),
        }
        let meta = std::fs::symlink_metadata(&mine).map_err(|e| e.to_string())?;
        if !meta.is_dir() {
            return Err(format!("{} is not a folder", mine.display()));
        }
        std::os::unix::fs::chown(&mine, Some(who.uid), None).map_err(|e| format!("{}: {e}", mine.display()))?;
        // The person's source: theirs alone, as their home is.
        std::fs::set_permissions(&mine, std::os::unix::fs::PermissionsExt::from_mode(0o700)).map_err(|e| format!("{}: {e}", mine.display()))?;
        let script = format!(
            r#"set -euo pipefail
rm -rf "$1"; mkdir -p "$1"
git -c safe.directory='*' -C "$2" archive --format=tar "$3" | tar -x -C "$1"
{CONTRACT}
[ -f "$c/app.env" ] || {{ echo "this version has no app.env: it is not an app Cove runs" >&2; exit 1; }}
grep -Eq '^APP_KIND=["'\'']?port' "$c/app.env" || {{ echo "this version is not a port app (APP_KIND=port)" >&2; exit 1; }}
if grep -q '^APP_PORT=' "$c/app.env"; then sed -i "s/^APP_PORT=.*/APP_PORT=$4/" "$c/app.env"; else echo "APP_PORT=$4" >>"$c/app.env"; fi
if [ -x "$c/build.sh" ]; then "$c/build.sh" >/dev/null 2>"$1/.cove-build.err" || {{ tail -n 20 "$1/.cove-build.err" >&2; exit 1; }}; fi
h="$(sed -n 's/^APP_HEALTH=["'\'']\{{0,1\}}\([^"'\'']*\).*/\1/p' "$c/app.env" | tail -n 1)"
echo "health=${{h:-/}}""#
        );
        let out = as_owner(&who, &script, &[&v.dir, &v.project_dir, &v.sha, &v.port.to_string()])?;
        Ok(out.lines().rev().find_map(|l| l.strip_prefix("health=")).filter(|h| h.starts_with('/')).unwrap_or("/").to_owned())
    }

    fn up(&self, v: &Ver) -> Result<(), String> {
        let who = owner_of(&v.project_dir)?;
        as_owner(&who, &format!(r#"{CONTRACT}; cd "$1"; WAIT=600 "$c/up.sh""#), &[&v.dir]).map(|_| ())
    }

    fn healthy(&self, port: u16, health: &str) -> bool {
        crate::host::apps::answers(port, health)
    }

    fn down(&self, v: &Ver) {
        if let Ok(who) = owner_of(&v.project_dir) {
            if let Err(e) = as_owner(&who, &format!(r#"{CONTRACT}; [ -x "$c/down.sh" ] || exit 0; cd "$1"; "$c/down.sh""#), &[&v.dir]) {
                eprintln!("multiuser: versions: down {} {}: {e}", v.host, v.ver);
            }
        }
    }

    fn remove(&self, v: &Ver) {
        if !v.dir.starts_with(&root_dir().display().to_string()) {
            return;
        }
        if let Ok(who) = owner_of(&v.project_dir) {
            let _ = as_owner(&who, r#"rm -rf -- "$1""#, &[&v.dir]);
        }
    }
}

/// The live table, opened once by `keep` (a connection of its own beside
/// routes.rs's), and the last word of a run or promote that ran on in the
/// background, per project.
static LIVE: OnceLock<Mutex<Connection>> = OnceLock::new();
static SAID: OnceLock<Mutex<std::collections::HashMap<String, String>>> = OnceLock::new();

fn said(host: &str) -> String {
    SAID.get_or_init(Default::default).lock().unwrap().get(host).cloned().unwrap_or_default()
}

fn say(host: &str, what: String) {
    SAID.get_or_init(Default::default).lock().unwrap().insert(host.to_owned(), what);
}

/// A connection of its own for a slow step (a build holds nothing).
fn conn() -> Result<Connection, String> {
    open(&routes::db_path()).map_err(|e| e.to_string())
}

/// Versions on, for a server whose routes are on: the table made, and every
/// 5 s what is due is stopped (`tick`).
pub fn keep() -> Result<(), String> {
    let domain = routes::domain().ok_or("routes are off")?.to_owned();
    let c = conn()?;
    let t = conn()?;
    LIVE.set(Mutex::new(c)).map_err(|_| "versions kept twice")?;
    std::thread::spawn(move || loop {
        for s in tick(&t, &System, &domain, now()) {
            println!("multiuser: versions - stopped {s} (drained)");
        }
        std::thread::sleep(Duration::from_secs(5));
    });
    Ok(())
}

/// The API (multiuser answer_on_behalf): `who` asks about `host`, which must
/// be theirs (`admin` may act on any). verb: "" (look), "run", "promote",
/// "stop", "pin", "unpin". run and promote go on in the background (a build
/// takes minutes); the view comes back at once and says "starting".
pub fn answer(who: &str, admin: bool, host: &str, ver: &str, verb: &str) -> Result<crate::api::AppVersions, String> {
    let domain = routes::domain().ok_or("versions side by side need a server routing its own domain (COVE_NAME in multiuser.env)")?.to_owned();
    let lim = Limits::from_env();
    let host = routes::norm(host);
    let lock = LIVE.get().ok_or("versions are not on in this server")?;
    {
        let c = lock.lock().unwrap();
        let p = project(&c, &domain, &host)?;
        if p.owner != who && !admin {
            return Err(format!("{host} is not one of your projects"));
        }
    }
    if !verb.is_empty() && !ver_ok(ver) {
        return Err(format!("{ver}: not a version (a commit's sha, or dev)"));
    }
    match verb {
        "" => {}
        "run" | "promote" => {
            let (h, v, verb, domain) = (host.clone(), ver.to_owned(), verb.to_owned(), domain.clone());
            say(&host, format!("{verb} {} …", ver_of(ver)));
            std::thread::spawn(move || {
                let r = conn().and_then(|mut c| match verb.as_str() {
                    "run" => start(&mut c, &System, &lim, &domain, &root_dir(), &h, &v).map(|v| format!("{} runs at {}", v.ver, version_name(&v.host, &domain, &v.ver).unwrap_or_default())),
                    _ => promote(&mut c, &System, &lim, &domain, &root_dir(), &h, &v, now()),
                });
                say(&h, r.unwrap_or_else(|e| e));
            });
            // A moment for a quick refusal (the limit, a bad name) to be said.
            std::thread::sleep(Duration::from_millis(300));
        }
        "stop" => say(&host, stop(&lock.lock().unwrap(), &System, &domain, &host, ver)?),
        "pin" | "unpin" => say(&host, pin(&lock.lock().unwrap(), &host, ver, verb == "pin")?),
        other => return Err(format!("{other}: not run, promote, stop, pin or unpin")),
    }
    let c = lock.lock().unwrap();
    Ok(view(&c, &lim, &domain, &host, &said(&host), now()))
}

/// `cove versions <host> [list | run <sha> | promote <sha|dev> | stop <ver> |
/// pin <ver> | unpin <ver> | tick]`, as root, on this server's routes.db
/// (COVE_STATE_DIR) under COVE_NAME's domain: what the API does, from a
/// terminal, waiting for each step.
pub fn cli(args: &[String]) -> i32 {
    let usage = "cove versions <host> [list | run <sha> | promote <sha|dev> | stop <ver> | pin <ver> | unpin <ver> | tick]";
    let domain = crate::api::primary_domain(&std::env::var("COVE_NAME").unwrap_or_default());
    let (Some(host), verb) = (args.first(), args.get(1).map_or("list", String::as_str)) else {
        eprintln!("{usage}");
        return 2;
    };
    if domain.is_empty() {
        eprintln!("versions: COVE_NAME is not set to a name under a domain");
        return 2;
    }
    let mut c = match open(&routes::db_path()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("versions: {}: {e}", routes::db_path().display());
            return 1;
        }
    };
    let lim = Limits::from_env();
    let arg = args.get(2).map_or("", String::as_str);
    let r = match verb {
        "list" => Ok(String::new()),
        "run" => start(&mut c, &System, &lim, &domain, &root_dir(), host, arg).map(|v| format!("{} runs at {} (port {})", v.ver, version_name(&v.host, &domain, &v.ver).unwrap_or_default(), v.port)),
        "promote" => promote(&mut c, &System, &lim, &domain, &root_dir(), host, arg, now()),
        "stop" => stop(&c, &System, &domain, host, arg),
        "pin" | "unpin" => pin(&c, host, arg, verb == "pin"),
        "tick" => Ok(tick(&c, &System, &domain, now()).join("\n")),
        _ => Err(usage.to_owned()),
    };
    match r {
        Ok(s) => {
            if !s.is_empty() {
                println!("{s}");
            }
            println!("{}", serde_json::to_string_pretty(&view(&c, &lim, &domain, host, "", now())).unwrap_or_default());
            0
        }
        Err(e) => {
            eprintln!("versions: {e}");
            1
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    const D: &str = "example.org";

    #[test]
    fn names() {
        assert_eq!(label_of("Blog.Example.org.", D).unwrap(), "blog");
        assert!(label_of("example.org", D).is_err(), "the apex has no label");
        assert!(label_of("a.b.example.org", D).unwrap_err().contains("more than one label"));
        assert!(label_of("blog.other.net", D).is_err());
        assert_eq!(version_name("blog.example.org", D, "a1b2c3d").unwrap(), "blog--a1b2c3d.example.org");
        assert_eq!(version_name("blog.example.org", D, DEV).unwrap(), "blog--dev.example.org");
        // A label already carrying -- is fine: names are looked up whole.
        assert_eq!(version_name("mine--app.example.org", D, DEV).unwrap(), "mine--app--dev.example.org");
        // Two letters put -- in places 3-4, which only xn-- may.
        assert!(version_name("ab.example.org", D, DEV).unwrap_err().contains("xn--"));
        assert!(version_name("abc.example.org", D, DEV).is_ok());
        assert!(version_name(&format!("{}.example.org", "a".repeat(55)), D, "a1b2c3d").unwrap_err().contains("63"));
        assert!(ver_ok("dev") && ver_ok("a1b2c3d") && ver_ok(&"f".repeat(40)));
        assert!(!ver_ok("a1b2c3") && !ver_ok("main") && !ver_ok("a1b2c3g") && !ver_ok(&"f".repeat(41)));
        assert_eq!(ver_of("A1B2C3D4E5"), "a1b2c3d");
    }

    /// A machine that does what it is told and writes down what happened.
    #[derive(Default)]
    struct Fake {
        /// Ports that answer.
        up: RefCell<Vec<u16>>,
        /// Ports that never will.
        broken: Vec<String>,
        next_port: RefCell<u16>,
        log: RefCell<Vec<String>>,
    }

    impl Runner for Fake {
        fn resolve(&self, _: &str, rev: &str) -> Result<String, String> {
            Ok(format!("{rev:0<40}"))
        }
        fn free_port(&self, also: &[u16]) -> Result<u16, String> {
            let mut p = self.next_port.borrow_mut();
            if *p == 0 {
                *p = 9100;
            }
            while also.contains(&*p) {
                *p += 1;
            }
            *p += 1;
            Ok(*p - 1)
        }
        fn lay_out(&self, v: &Ver) -> Result<String, String> {
            self.log.borrow_mut().push(format!("lay {}", v.ver));
            Ok("/health".into())
        }
        fn up(&self, v: &Ver) -> Result<(), String> {
            self.log.borrow_mut().push(format!("up {}", v.ver));
            if !self.broken.contains(&v.ver) {
                self.up.borrow_mut().push(v.port);
            }
            Ok(())
        }
        fn healthy(&self, port: u16, _: &str) -> bool {
            self.up.borrow().contains(&port)
        }
        fn down(&self, v: &Ver) {
            self.log.borrow_mut().push(format!("down {}", v.ver));
            self.up.borrow_mut().retain(|p| *p != v.port);
        }
        fn remove(&self, v: &Ver) {
            self.log.borrow_mut().push(format!("rm {}", v.ver));
        }
        fn sleep(&self, _: Duration) {}
    }

    fn lim() -> Limits {
        Limits { max: 2, drain: Duration::from_secs(60), health_wait: Duration::from_secs(3) }
    }

    /// A table with blog.example.org's working copy on 8840 (the scan's row).
    fn db_file() -> PathBuf {
        std::env::temp_dir().join(format!("cove-versions-{}-{:?}.db", std::process::id(), std::thread::current().id()))
    }

    fn db() -> Connection {
        let p = db_file();
        let _ = std::fs::remove_file(&p);
        let mut c = open(&p).unwrap();
        let wc = std::env::temp_dir().display().to_string();
        routes::replace_scan(&mut c, D, &[Route { host: "blog.example.org".into(), owner: "ann".into(), project_dir: wc, port: 8840, public: true, ..Default::default() }]).unwrap();
        c
    }

    fn port_of(c: &Connection, host: &str) -> Option<u16> {
        routes::lookup(c, D, host).map(|r| r.port)
    }

    fn root() -> PathBuf {
        PathBuf::from("/nonexistent/versions")
    }

    #[test]
    fn side_by_side_then_promote_then_back() {
        let mut c = db();
        let f = Fake { up: RefCell::new(vec![8840]), ..Default::default() };
        let v1 = start(&mut c, &f, &lim(), D, &root(), "blog.example.org", "aaaaaaa1").unwrap();
        let v2 = start(&mut c, &f, &lim(), D, &root(), "blog.example.org", "bbbbbbb2").unwrap();
        assert_ne!(v1.port, v2.port);
        assert_eq!(port_of(&c, "blog--aaaaaaa.example.org"), Some(v1.port));
        assert_eq!(port_of(&c, "blog--bbbbbbb.example.org"), Some(v2.port));
        // Nothing promoted: the name is the working copy's, the scan's row.
        assert_eq!(port_of(&c, "blog.example.org"), Some(8840));
        assert!(port_of(&c, "blog--dev.example.org").is_none());
        // Running again is the same one.
        assert_eq!(start(&mut c, &f, &lim(), D, &root(), "blog.example.org", "aaaaaaa1").unwrap().port, v1.port);
        // The limit (2 here): a third is refused, saying why.
        let e = start(&mut c, &f, &lim(), D, &root(), "blog.example.org", "ccccccc3").unwrap_err();
        assert!(e.contains("already runs 2 versions"), "{e}");

        promote(&mut c, &f, &lim(), D, &root(), "blog.example.org", "aaaaaaa", 1000).unwrap();
        assert_eq!(port_of(&c, "blog.example.org"), Some(v1.port));
        assert_eq!(port_of(&c, "blog--dev.example.org"), Some(8840), "the working copy keeps a name");
        // The scan cannot take the name back while something is promoted.
        routes::replace_scan(&mut c, D, &[Route { host: "blog.example.org".into(), owner: "ann".into(), project_dir: std::env::temp_dir().display().to_string(), port: 8840, public: true, ..Default::default() }]).unwrap();
        assert_eq!(port_of(&c, "blog.example.org"), Some(v1.port));

        let said = promote(&mut c, &f, &lim(), D, &root(), "blog.example.org", "bbbbbbb", 1000).unwrap();
        assert!(said.contains("aaaaaaa drains for 60 s"), "{said}");
        assert_eq!(port_of(&c, "blog.example.org"), Some(v2.port));
        let old = get(&c, "blog.example.org", "aaaaaaa").unwrap();
        assert_eq!((old.state.as_str(), old.promoted, old.drain_until), ("draining", false, 1060));
        assert!(f.healthy(v1.port, "/"), "the old one still serves what it had");

        // Rollback while it drains: instant, no new start.
        let starts = f.log.borrow().iter().filter(|l| l.starts_with("up ")).count();
        promote(&mut c, &f, &lim(), D, &root(), "blog.example.org", "aaaaaaa", 1010).unwrap();
        assert_eq!(f.log.borrow().iter().filter(|l| l.starts_with("up ")).count(), starts);
        assert_eq!(port_of(&c, "blog.example.org"), Some(v1.port));
        assert_eq!(get(&c, "blog.example.org", "aaaaaaa").unwrap().drain_until, 0);

        // Back to the working copy: the scan's row again, the dev name gone.
        promote(&mut c, &f, &lim(), D, &root(), "blog.example.org", DEV, 1020).unwrap();
        assert_eq!(port_of(&c, "blog.example.org"), Some(8840));
        assert!(port_of(&c, "blog--dev.example.org").is_none());
        let src: String = c.query_row("SELECT source FROM routes WHERE host = 'blog.example.org'", [], |r| r.get(0)).unwrap();
        assert_eq!(src, "scan");
        // The promoted one cannot be stopped; others can.
        promote(&mut c, &f, &lim(), D, &root(), "blog.example.org", "bbbbbbb", 1030).unwrap();
        assert!(stop(&c, &f, D, "blog.example.org", "bbbbbbb").unwrap_err().contains("promote another"));
        stop(&c, &f, D, "blog.example.org", "aaaaaaa").unwrap();
        assert!(port_of(&c, "blog--aaaaaaa.example.org").is_none());
        assert!(!f.healthy(v1.port, "/"));
    }

    #[test]
    fn a_version_that_does_not_answer_is_never_switched_to() {
        let mut c = db();
        let f = Fake { up: RefCell::new(vec![8840]), broken: vec!["bbbbbbb".into()], ..Default::default() };
        let v1 = start(&mut c, &f, &lim(), D, &root(), "blog.example.org", "aaaaaaa").unwrap();
        promote(&mut c, &f, &lim(), D, &root(), "blog.example.org", "aaaaaaa", 0).unwrap();
        let e = promote(&mut c, &f, &lim(), D, &root(), "blog.example.org", "bbbbbbb", 0).unwrap_err();
        assert!(e.contains("did not answer"), "{e}");
        // The name never moved, the old one still serves, the new one is stopped.
        assert_eq!(port_of(&c, "blog.example.org"), Some(v1.port));
        assert!(f.healthy(v1.port, "/"));
        assert_eq!(promoted(&c, "blog.example.org").unwrap().ver, "aaaaaaa");
        assert!(f.log.borrow().contains(&"down bbbbbbb".to_owned()));
        let b = get(&c, "blog.example.org", "bbbbbbb").unwrap();
        assert_eq!(b.state, "failed", "said, and not counted against the limit");
        assert!(port_of(&c, "blog--bbbbbbb.example.org").is_none());
        // A working copy that does not answer is not switched to either.
        f.up.borrow_mut().retain(|p| *p != 8840);
        assert!(promote(&mut c, &f, &lim(), D, &root(), "blog.example.org", DEV, 0).unwrap_err().contains("does not answer"));
        assert_eq!(port_of(&c, "blog.example.org"), Some(v1.port));
    }

    #[test]
    fn draining_ends_on_time_unless_pinned_or_back() {
        let mut c = db();
        let f = Fake { up: RefCell::new(vec![8840]), ..Default::default() };
        let l = Limits { max: 3, ..lim() };
        for v in ["aaaaaaa", "bbbbbbb", "ccccccc"] {
            start(&mut c, &f, &l, D, &root(), "blog.example.org", v).unwrap();
        }
        pin(&c, "blog.example.org", "bbbbbbb", true).unwrap();
        promote(&mut c, &f, &l, D, &root(), "blog.example.org", "aaaaaaa", 100).unwrap();
        promote(&mut c, &f, &l, D, &root(), "blog.example.org", "bbbbbbb", 200).unwrap(); // a drains until 260
        promote(&mut c, &f, &l, D, &root(), "blog.example.org", "ccccccc", 210).unwrap(); // b pinned: kept up
        assert!(tick(&c, &f, D, 259).is_empty(), "not before its drain is over");
        assert_eq!(tick(&c, &f, D, 260), ["blog.example.org aaaaaaa"]);
        assert!(get(&c, "blog.example.org", "aaaaaaa").is_none());
        assert!(port_of(&c, "blog--aaaaaaa.example.org").is_none());
        assert_eq!(get(&c, "blog.example.org", "bbbbbbb").unwrap().state, "up");
        assert!(tick(&c, &f, D, 10_000).is_empty(), "pinned, it stays");
        // Unpinned it stays up until it is replaced again (it is not draining).
        pin(&c, "blog.example.org", "bbbbbbb", false).unwrap();
        assert!(tick(&c, &f, D, 10_000).is_empty());
        // A version taken back before its drain ends is not stopped.
        promote(&mut c, &f, &l, D, &root(), "blog.example.org", "bbbbbbb", 300).unwrap(); // c drains until 360
        promote(&mut c, &f, &l, D, &root(), "blog.example.org", "ccccccc", 310).unwrap(); // b drains until 370
        assert_eq!(tick(&c, &f, D, 400), ["blog.example.org bbbbbbb"]);
        assert_eq!(promoted(&c, "blog.example.org").unwrap().ver, "ccccccc");
    }

    #[test]
    fn the_supervisor_keeps_running_versions_and_never_drained_ones() {
        let mut c = db();
        // The supervisor's apps table, in the same file (supervisor.rs open).
        crate::server::supervisor::open(&db_file()).unwrap();
        let f = Fake { up: RefCell::new(vec![8840]), ..Default::default() };
        let v1 = start(&mut c, &f, &lim(), D, &root(), "blog.example.org", "aaaaaaa").unwrap();
        let desired = |c: &Connection, d: &str| c.query_row("SELECT desired FROM apps WHERE project_dir = ?1", params![d], |r| r.get::<_, String>(0)).ok();
        assert_eq!(desired(&c, &v1.dir).as_deref(), Some("up"));
        let v2 = start(&mut c, &f, &lim(), D, &root(), "blog.example.org", "bbbbbbb").unwrap();
        promote(&mut c, &f, &lim(), D, &root(), "blog.example.org", "aaaaaaa", 0).unwrap();
        promote(&mut c, &f, &lim(), D, &root(), "blog.example.org", "bbbbbbb", 0).unwrap();
        // Draining: still up, still wanted.
        assert_eq!(desired(&c, &v1.dir).as_deref(), Some("up"));
        tick(&c, &f, D, 60);
        assert_eq!(desired(&c, &v1.dir).as_deref(), Some("down"), "a drained version is never started again");
        assert_eq!(desired(&c, &v2.dir).as_deref(), Some("up"));
        // The rows the supervisor walks: the promoted name and v2's own, both
        // apps on v2's port.
        let routed = crate::server::supervisor::routed(&c, D);
        assert!(routed.iter().any(|(_, d, p)| *d == v2.dir && *p == v2.port), "{routed:?}");
        assert!(!routed.iter().any(|(_, d, _)| *d == v1.dir), "{routed:?}");
    }

    #[test]
    fn version_names_never_take_another_projects() {
        let mut c = db();
        let f = Fake { up: RefCell::new(vec![8840]), ..Default::default() };
        // Someone's project is already called blog--aaaaaaa.
        routes::set_manual(&c, D, &Route { host: "blog--aaaaaaa.example.org".into(), owner: "bob".into(), project_dir: "/home/bob/p".into(), port: 8850, public: true, ..Default::default() }).unwrap();
        let e = start(&mut c, &f, &lim(), D, &root(), "blog.example.org", "aaaaaaa").unwrap_err();
        assert!(e.contains("already bob's project"), "{e}");
        assert_eq!(port_of(&c, "blog--aaaaaaa.example.org"), Some(8850));
        // And a project with no one-label name has no versions.
        routes::replace_scan(&mut c, D, &[Route { host: "a.b.example.org".into(), owner: "ann".into(), project_dir: "/tmp".into(), port: 8841, public: true, ..Default::default() }]).unwrap();
        assert!(start(&mut c, &f, &lim(), D, &root(), "a.b.example.org", "aaaaaaa").unwrap_err().contains("more than one label"));
    }
}

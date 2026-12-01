//! Which project answers at which name, for `cove multiuser` (operator,
//! 2026-12-01: Cove replaces the platform's serving stack - nginx, the R Host
//! router and Postgres - on a box handed one domain and its wildcard, with
//! only CVMFS on it). One row per name, in SQLite that Cove owns (Postgres is
//! being retired for SQLite + Litestream):
//!
//!   routes(host, owner, project_dir, port, public, source, updated_at)
//!
//! `host` is the project's folder name, lower case: a project is reached at
//! its own name, as `cove serve` does for one person (host.rs project_port).
//! `owner` is the person whose folder it is; `port` and `public` are the
//! project's .cove/app.env APP_PORT and APP_PUBLIC. `source` says who wrote
//! the row: `scan` rows are the scanner's, refreshed from every account's
//! projects and deleted when the project goes; `manual` rows are never touched
//! by the scan - the place for aliases and side-by-side versions.
//!
//! Only names equal to or under the box's domain (api.rs primary_domain of
//! COVE_NAME) are kept or answered: a row for any other name would let the
//! server answer, and ask for a certificate for, a name that is not its own.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};

#[derive(Clone, Debug, PartialEq)]
pub struct Route {
    pub host: String,
    pub owner: String,
    pub project_dir: String,
    pub port: u16,
    pub public: bool,
}

/// $COVE_STATE_DIR/routes.db, /var/lib/cove/routes.db by default: beside
/// multiuser's sessions.json, so a test server pointed elsewhere keeps both
/// out of the live server's way.
pub fn db_path() -> PathBuf {
    PathBuf::from(std::env::var("COVE_STATE_DIR").unwrap_or_else(|_| "/var/lib/cove".into())).join("routes.db")
}

/// The table, made if new. WAL so the scanner's writes never block a request's
/// read; a busy timeout so two writers wait rather than fail.
pub fn open(path: &Path) -> rusqlite::Result<Connection> {
    if let Some(d) = path.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let c = Connection::open(path)?;
    c.pragma_update(None, "journal_mode", "wal")?;
    c.busy_timeout(Duration::from_secs(5))?;
    c.execute_batch(
        "CREATE TABLE IF NOT EXISTS routes(
            host TEXT PRIMARY KEY,
            owner TEXT NOT NULL,
            project_dir TEXT NOT NULL,
            port INTEGER NOT NULL,
            public INTEGER NOT NULL DEFAULT 0,
            source TEXT NOT NULL CHECK(source IN ('scan','manual')),
            updated_at TEXT NOT NULL
        );",
    )?;
    Ok(c)
}

/// A name as a request or a folder spells it, compared the one way.
pub fn norm(host: &str) -> String {
    host.trim().trim_end_matches('.').to_ascii_lowercase()
}

/// `host` is the domain or a name under it. No domain, nothing is.
pub fn under(host: &str, domain: &str) -> bool {
    let (h, d) = (norm(host), norm(domain));
    !d.is_empty() && (h == d || h.ends_with(&format!(".{d}")))
}

/// The scan's rows made to be `found`: new and changed ones written, ones
/// whose project went deleted. Rows outside `domain` are dropped, and a
/// manual row for the same name keeps it. Returns (written, deleted).
pub fn replace_scan(c: &mut Connection, domain: &str, found: &[Route]) -> rusqlite::Result<(usize, usize)> {
    let tx = c.transaction()?;
    let mut written = 0;
    let mut keep = std::collections::HashSet::new();
    for r in found.iter().filter(|r| under(&r.host, domain)) {
        let host = norm(&r.host);
        if !keep.insert(host.clone()) {
            continue; // the first account to have a name keeps it
        }
        written += tx.execute(
            "INSERT INTO routes(host, owner, project_dir, port, public, source, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, 'scan', strftime('%Y-%m-%dT%H:%M:%SZ','now'))
             ON CONFLICT(host) DO UPDATE SET owner = excluded.owner, project_dir = excluded.project_dir,
                 port = excluded.port, public = excluded.public, updated_at = excluded.updated_at
             WHERE routes.source = 'scan' AND (routes.owner IS NOT excluded.owner OR routes.project_dir IS NOT excluded.project_dir
                 OR routes.port IS NOT excluded.port OR routes.public IS NOT excluded.public)",
            params![host, r.owner, r.project_dir, r.port, r.public as i64],
        )?;
    }
    let stale: Vec<String> = {
        let mut st = tx.prepare("SELECT host FROM routes WHERE source = 'scan'")?;
        let all = st.query_map([], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<Vec<_>>>()?;
        all.into_iter().filter(|h| !keep.contains(h)).collect()
    };
    for h in &stale {
        tx.execute("DELETE FROM routes WHERE host = ?1 AND source = 'scan'", params![h])?;
    }
    tx.commit()?;
    Ok((written, stale.len()))
}

/// A row written by hand (an alias, a second version side by side): the scan
/// leaves it alone. Refused outside `domain`.
pub fn set_manual(c: &Connection, domain: &str, r: &Route) -> Result<(), String> {
    if !under(&r.host, domain) {
        return Err(format!("{} is not under {domain}", r.host));
    }
    c.execute(
        "INSERT INTO routes(host, owner, project_dir, port, public, source, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 'manual', strftime('%Y-%m-%dT%H:%M:%SZ','now'))
         ON CONFLICT(host) DO UPDATE SET owner = excluded.owner, project_dir = excluded.project_dir, port = excluded.port,
             public = excluded.public, source = 'manual', updated_at = excluded.updated_at",
        params![norm(&r.host), r.owner, r.project_dir, r.port, r.public as i64],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// The route for `host`, only when it is under `domain`.
pub fn lookup(c: &Connection, domain: &str, host: &str) -> Option<Route> {
    if !under(host, domain) {
        return None;
    }
    c.query_row("SELECT host, owner, project_dir, port, public FROM routes WHERE host = ?1", params![norm(host)], |row| {
        Ok(Route { host: row.get(0)?, owner: row.get(1)?, project_dir: row.get(2)?, port: row.get::<_, i64>(3)? as u16, public: row.get::<_, i64>(4)? != 0 })
    })
    .optional()
    .ok()
    .flatten()
}

/// The server's routes: its domain and the open table. Set once by `start`;
/// unset (no COVE_NAME, or the database would not open) nothing is routed.
static LIVE: OnceLock<(String, Mutex<Connection>)> = OnceLock::new();

/// Open the table at `path` for `domain` and keep the scan's rows current:
/// `scan` lists every project now, run every 30 s on a thread of its own.
pub fn start(path: &Path, domain: &str, scan: impl Fn() -> Vec<Route> + Send + 'static) -> Result<(), String> {
    if domain.is_empty() {
        return Err("no domain (COVE_NAME is not a name under one)".into());
    }
    let reader = open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut writer = open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    LIVE.set((domain.to_owned(), Mutex::new(reader))).map_err(|_| "routes started twice".to_owned())?;
    let domain = domain.to_owned();
    std::thread::spawn(move || loop {
        let found = scan();
        match replace_scan(&mut writer, &domain, &found) {
            Ok((0, 0)) => {}
            Ok((w, d)) => println!("multiuser: routes - {w} written, {d} gone ({} projects with a port under {domain})", found.len()),
            Err(e) => eprintln!("multiuser: routes scan: {e}"),
        }
        std::thread::sleep(Duration::from_secs(30));
    });
    Ok(())
}

/// The route for a request's name, from the live table.
pub fn find(host: &str) -> Option<Route> {
    let (domain, c) = LIVE.get()?;
    lookup(&c.lock().unwrap(), domain, host)
}

/// The live domain, when routes are on.
pub fn domain() -> Option<&'static str> {
    LIVE.get().map(|(d, _)| d.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn r(host: &str, port: u16) -> Route {
        Route { host: host.into(), owner: "ann".into(), project_dir: format!("/home/ann/.cove/projects/{}", host.to_ascii_lowercase()), port, public: false }
    }

    fn db() -> Connection {
        let p = std::env::temp_dir().join(format!("cove-routes-{}-{:?}.db", std::process::id(), std::thread::current().id()));
        let _ = std::fs::remove_file(&p);
        open(&p).unwrap()
    }

    #[test]
    fn names_under_the_domain_only() {
        assert!(under("blog.example.org", "example.org"));
        assert!(under("Example.org.", "example.org"));
        assert!(!under("blog.example.org.evil.com", "example.org"));
        assert!(!under("notexample.org", "example.org"));
        assert!(!under("blog.example.org", ""));
    }

    #[test]
    fn scan_rows_follow_the_projects() {
        let mut c = db();
        assert_eq!(replace_scan(&mut c, "example.org", &[r("Blog.example.org", 8840), r("shop.example.org", 8841)]).unwrap(), (2, 0));
        assert_eq!(lookup(&c, "example.org", "blog.example.org").map(|x| x.port), Some(8840));
        // Unchanged: nothing written.
        assert_eq!(replace_scan(&mut c, "example.org", &[r("blog.example.org", 8840), r("shop.example.org", 8841)]).unwrap(), (0, 0));
        // shop went, blog moved port.
        assert_eq!(replace_scan(&mut c, "example.org", &[r("blog.example.org", 8850)]).unwrap(), (1, 1));
        assert_eq!(lookup(&c, "example.org", "blog.example.org").map(|x| x.port), Some(8850));
        assert!(lookup(&c, "example.org", "shop.example.org").is_none());
    }

    #[test]
    fn manual_rows_survive_the_scan() {
        let mut c = db();
        set_manual(&c, "example.org", &Route { public: true, ..r("v2.blog.example.org", 9001) }).unwrap();
        set_manual(&c, "example.org", &r("blog.example.org", 9002)).unwrap();
        replace_scan(&mut c, "example.org", &[r("blog.example.org", 8840)]).unwrap();
        replace_scan(&mut c, "example.org", &[]).unwrap();
        assert_eq!(lookup(&c, "example.org", "v2.blog.example.org").map(|x| (x.port, x.public)), Some((9001, true)));
        assert_eq!(lookup(&c, "example.org", "blog.example.org").map(|x| x.port), Some(9002));
    }

    #[test]
    fn out_of_domain_is_refused() {
        let mut c = db();
        assert_eq!(replace_scan(&mut c, "example.org", &[r("evil.com", 8840), r("example.org.evil.com", 8841)]).unwrap(), (0, 0));
        assert!(set_manual(&c, "example.org", &r("evil.com", 8840)).is_err());
        assert!(lookup(&c, "example.org", "evil.com").is_none());
        // A row from another domain's day is not answered under this one.
        set_manual(&c, "other.net", &r("app.other.net", 8842)).unwrap();
        assert!(lookup(&c, "example.org", "app.other.net").is_none());
    }
}

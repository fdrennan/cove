//! Which project answers at which name, for `cove multiuser` (operator,
//! 2026-12-01: Cove replaces the platform's serving stack - nginx, the R Host
//! router and Postgres - on a box handed one domain and its wildcard, with
//! only CVMFS on it). One row per name, in SQLite that Cove owns (Postgres is
//! being retired for SQLite + Litestream):
//!
//!   routes(host, owner, project_dir, port, public, source, updated_at, access)
//!
//! `host` is the project's folder name, lower case: a project is reached at
//! its own name, as `cove serve` does for one person (host.rs project_port).
//! `owner` is the person whose folder it is; `port` and `public` are the
//! project's .cove/app.env APP_PORT and APP_PUBLIC. `access` is who may open
//! it (auth/access.rs: public, signed_in, owner, admin, password - from
//! APP_ACCESS, APP_PUBLIC=1 meaning public); `public` stays, written as
//! access = public, for readers of the first schema. `source` says who wrote
//! the row: `scan` rows are the scanner's, refreshed from every account's
//! projects and deleted when the project goes; `manual` rows are never touched
//! by the scan - the place for aliases and side-by-side versions.
//!
//! `kind` and `via` (operator, 2026-12-01: one Shiny app per domain per
//! owner, its subdomains' module projects served inside it). An `app` row is
//! a process on `port`. A `module` row has no port of its own: `via` names
//! the domain host that serves it, a row keyed `<domain>@<owner>` (never a
//! name a request can carry), and its port is read from that row on every
//! lookup - one place for it, so a domain host that moves port moves every
//! module with it. The request reaches the domain host with the module's
//! name in X-Forwarded-Host (server.rs request_head_for), which is how it
//! picks the module. A module whose domain host has no row answers nothing.
//!
//! Only names equal to or under the box's domain (api.rs primary_domain of
//! COVE_NAME) are kept or answered: a row for any other name would let the
//! server answer, and ask for a certificate for, a name that is not its own.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Route {
    pub host: String,
    pub owner: String,
    pub project_dir: String,
    pub port: u16,
    pub public: bool,
    /// Who may open it. A row from before this column reads as public when
    /// `public` says so, else owner.
    pub access: crate::server::auth::access::Access,
    /// A module: the domain host's key (`<domain>@<owner>`, `host_key`) that
    /// serves it; empty for an app on its own port.
    pub via: String,
}

/// The key of the row for `owner`'s Shiny host of `domain`: not a name, so no
/// request or certificate question can match it.
pub fn host_key(domain: &str, owner: &str) -> String {
    format!("{}@{owner}", norm(domain))
}

/// The name part of a row's key: the host itself, or a domain host's domain.
fn name_of(key: &str) -> &str {
    key.split('@').next().unwrap_or(key)
}

impl Route {
    /// `app` or `module`, as the table's `kind` says it: a module is a row
    /// served through another (`via`).
    pub fn kind(&self) -> &'static str {
        if self.via.is_empty() { "app" } else { "module" }
    }

    /// The level to enforce: `access`, except that a row written with only
    /// `public` set (by code that predates `access`) stays public.
    pub fn level(&self) -> crate::server::auth::access::Access {
        use crate::server::auth::access::Access;
        if self.public && self.access == Access::Owner {
            Access::Public
        } else {
            self.access
        }
    }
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
    // Who may open it (step 5), added to a table the first schema made.
    let has_access = c.prepare("SELECT 1 FROM pragma_table_info('routes') WHERE name = 'access'")?.exists([])?;
    if !has_access {
        c.execute_batch("ALTER TABLE routes ADD COLUMN access TEXT")?;
    }
    // App or module, and a module's domain host (`via`), added the same way.
    let has_kind = c.prepare("SELECT 1 FROM pragma_table_info('routes') WHERE name = 'kind'")?.exists([])?;
    if !has_kind {
        c.execute_batch("ALTER TABLE routes ADD COLUMN kind TEXT NOT NULL DEFAULT 'app' CHECK(kind IN ('app','module')); ALTER TABLE routes ADD COLUMN via TEXT;")?;
    }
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
    for r in found.iter().filter(|r| under(name_of(&r.host), domain)) {
        let host = norm(&r.host);
        if !keep.insert(host.clone()) {
            continue; // the first account to have a name keeps it
        }
        written += tx.execute(
            "INSERT INTO routes(host, owner, project_dir, port, public, source, updated_at, access, kind, via)
             VALUES (?1, ?2, ?3, ?4, ?5, 'scan', strftime('%Y-%m-%dT%H:%M:%SZ','now'), ?6, ?7, NULLIF(?8, ''))
             ON CONFLICT(host) DO UPDATE SET owner = excluded.owner, project_dir = excluded.project_dir,
                 port = excluded.port, public = excluded.public, updated_at = excluded.updated_at, access = excluded.access,
                 kind = excluded.kind, via = excluded.via
             WHERE routes.source = 'scan' AND (routes.owner IS NOT excluded.owner OR routes.project_dir IS NOT excluded.project_dir
                 OR routes.port IS NOT excluded.port OR routes.public IS NOT excluded.public OR routes.access IS NOT excluded.access
                 OR routes.kind IS NOT excluded.kind OR routes.via IS NOT excluded.via)",
            params![host, r.owner, r.project_dir, r.port, (r.level() == crate::server::auth::access::Access::Public) as i64, r.level().as_str(), r.kind(), norm(&r.via)],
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
    if !under(name_of(&r.host), domain) {
        return Err(format!("{} is not under {domain}", r.host));
    }
    c.execute(
        "INSERT INTO routes(host, owner, project_dir, port, public, source, updated_at, access, kind, via)
         VALUES (?1, ?2, ?3, ?4, ?5, 'manual', strftime('%Y-%m-%dT%H:%M:%SZ','now'), ?6, ?7, NULLIF(?8, ''))
         ON CONFLICT(host) DO UPDATE SET owner = excluded.owner, project_dir = excluded.project_dir, port = excluded.port,
             public = excluded.public, source = 'manual', updated_at = excluded.updated_at, access = excluded.access,
             kind = excluded.kind, via = excluded.via",
        params![norm(&r.host), r.owner, r.project_dir, r.port, (r.level() == crate::server::auth::access::Access::Public) as i64, r.level().as_str(), r.kind(), norm(&r.via)],
    )
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// The route for `host`, only when it is under `domain`. A module's port is
/// its domain host's, read here; a module whose domain host has no row, and a
/// domain host's own key (not a name), are not found.
pub fn lookup(c: &Connection, domain: &str, host: &str) -> Option<Route> {
    if !under(host, domain) || host.contains('@') {
        return None;
    }
    let sql = "SELECT r.host, r.owner, r.project_dir, COALESCE(h.port, r.port), r.public, r.access, COALESCE(r.via, '')
               FROM routes r LEFT JOIN routes h ON r.kind = 'module' AND h.host = r.via AND h.kind = 'app'
               WHERE r.host = ?1 AND (r.kind = 'app' OR h.host IS NOT NULL)";
    c.query_row(sql, params![norm(host)], |row| {
        let public = row.get::<_, i64>(4)? != 0;
        // An unknown or missing level is owner (or public, for a first-schema
        // row that said so): never wider than the row meant.
        let access = row.get::<_, Option<String>>(5)?.and_then(|a| crate::server::auth::access::Access::parse(&a)).unwrap_or_default();
        Ok(Route { host: row.get(0)?, owner: row.get(1)?, project_dir: row.get(2)?, port: row.get::<_, i64>(3)? as u16, public, access, via: row.get(6)? })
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
        // The folder as the scan finds it: one spelling, whatever case the
        // name is written in here.
        Route { host: host.into(), owner: "ann".into(), project_dir: format!("/home/ann/.cove/projects/{}", host.to_ascii_lowercase()), port, ..Default::default() }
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

    #[test]
    fn modules_take_their_domain_hosts_port() {
        let mut c = db();
        let key = host_key("example.org", "ann");
        let m = |h: &str| Route { via: key.clone(), ..r(h, 0) };
        replace_scan(&mut c, "example.org", &[r(&key, 8900), m("example.org"), m("blog.example.org"), r("shop.example.org", 8841)]).unwrap();
        assert_eq!(lookup(&c, "example.org", "blog.example.org").map(|x| (x.port, x.via)), Some((8900, key.clone())));
        assert_eq!(lookup(&c, "example.org", "example.org").map(|x| x.port), Some(8900));
        assert_eq!(lookup(&c, "example.org", "shop.example.org").map(|x| (x.port, x.via)), Some((8841, String::new())));
        // The key is not a name.
        assert!(lookup(&c, "example.org", &key).is_none());
        // The domain host moves: every module moves with it.
        replace_scan(&mut c, "example.org", &[r(&key, 8901), m("example.org"), m("blog.example.org")]).unwrap();
        assert_eq!(lookup(&c, "example.org", "blog.example.org").map(|x| x.port), Some(8901));
        // Gone: its modules answer nothing.
        replace_scan(&mut c, "example.org", &[m("blog.example.org")]).unwrap();
        assert!(lookup(&c, "example.org", "blog.example.org").is_none());
        // A domain host for another domain is refused like any other name.
        assert_eq!(replace_scan(&mut c, "example.org", &[r(&host_key("evil.com", "ann"), 8902)]).unwrap().0, 0);
    }

    #[test]
    fn access_is_kept_and_first_schema_rows_read_safely() {
        use crate::server::auth::access::Access;
        let mut c = db();
        replace_scan(&mut c, "example.org", &[Route { access: Access::Password, ..r("pw.example.org", 8840) }, Route { access: Access::Public, ..r("pub.example.org", 8841) }, r("own.example.org", 8842)]).unwrap();
        assert_eq!(lookup(&c, "example.org", "pw.example.org").map(|x| x.level()), Some(Access::Password));
        assert_eq!(lookup(&c, "example.org", "pub.example.org").map(|x| (x.level(), x.public)), Some((Access::Public, true)));
        assert_eq!(lookup(&c, "example.org", "own.example.org").map(|x| x.level()), Some(Access::Owner));
        // A level change alone is written.
        assert_eq!(replace_scan(&mut c, "example.org", &[Route { access: Access::Admin, ..r("pw.example.org", 8840) }, Route { access: Access::Public, ..r("pub.example.org", 8841) }, r("own.example.org", 8842)]).unwrap(), (1, 0));
        assert_eq!(lookup(&c, "example.org", "pw.example.org").map(|x| x.level()), Some(Access::Admin));
        // Rows from the first schema (no access column yet), and junk in it.
        c.execute("UPDATE routes SET access = NULL WHERE host = 'pub.example.org'", []).unwrap();
        c.execute("UPDATE routes SET access = NULL WHERE host = 'own.example.org'", []).unwrap();
        c.execute("UPDATE routes SET access = 'everyone' WHERE host = 'pw.example.org'", []).unwrap();
        assert_eq!(lookup(&c, "example.org", "pub.example.org").map(|x| x.level()), Some(Access::Public));
        assert_eq!(lookup(&c, "example.org", "own.example.org").map(|x| x.level()), Some(Access::Owner));
        assert_eq!(lookup(&c, "example.org", "pw.example.org").map(|x| x.level()), Some(Access::Owner));
        // A routes.db made by the first schema gains the column on open.
        let p = std::env::temp_dir().join(format!("cove-routes-old-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&p);
        Connection::open(&p).unwrap().execute_batch("CREATE TABLE routes(host TEXT PRIMARY KEY, owner TEXT NOT NULL, project_dir TEXT NOT NULL, port INTEGER NOT NULL, public INTEGER NOT NULL DEFAULT 0, source TEXT NOT NULL, updated_at TEXT NOT NULL); INSERT INTO routes VALUES ('a.example.org','ann','/x',1,1,'manual','t');").unwrap();
        let c = open(&p).unwrap();
        assert_eq!(lookup(&c, "example.org", "a.example.org").map(|x| x.level()), Some(Access::Public));
    }
}

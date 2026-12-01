//! auth.db: who is signed in, page passwords, sign-ins under way with a
//! provider, and the key the page-password cookies are signed with.
//!
//!   sessions(id_hash, account, email, created, last_seen, expires, method)
//!   route_passwords(host, hash, set_by, updated_at, generation)
//!   oidc_pending(state_hash, nonce, verifier, next, created)
//!   meta(k, v)
//!
//! `id_hash` is the SHA-256 of the cookie, so the file signs no one in.
//! Times are Unix seconds. A session lasts `IDLE` from its last use, never
//! past `ABSOLUTE` from its sign-in; use is written at most every `TOUCH`, so
//! a page's polling does not write the file every second. The file is root's
//! alone (0600): it holds password hashes and in-flight PKCE verifiers.

use std::path::Path;
use std::sync::{Mutex, OnceLock};
use std::time::Duration;

use rusqlite::{params, Connection, OptionalExtension};

/// A session ends after this long unused.
pub const IDLE: i64 = 12 * 3600;
/// ... and this long after its sign-in, used or not.
pub const ABSOLUTE: i64 = 30 * 24 * 3600;
const TOUCH: i64 = 300;
/// A sign-in sent to a provider must come back within this.
pub const PENDING: i64 = 600;

#[derive(Clone, Debug, PartialEq)]
pub struct Session {
    pub account: String,
    pub email: String,
    pub method: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Pending {
    pub nonce: String,
    pub verifier: String,
    pub next: String,
}

pub struct Store {
    c: Mutex<Connection>,
}

impl Store {
    pub fn open(path: &Path) -> rusqlite::Result<Store> {
        if let Some(d) = path.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let c = Connection::open(path)?;
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
        }
        c.pragma_update(None, "journal_mode", "wal")?;
        c.busy_timeout(Duration::from_secs(5))?;
        c.execute_batch(
            "CREATE TABLE IF NOT EXISTS sessions(
                id_hash TEXT PRIMARY KEY,
                account TEXT NOT NULL,
                email TEXT NOT NULL DEFAULT '',
                created INTEGER NOT NULL,
                last_seen INTEGER NOT NULL,
                expires INTEGER NOT NULL,
                method TEXT NOT NULL CHECK(method IN ('pam','oidc'))
            );
            CREATE INDEX IF NOT EXISTS sessions_expires ON sessions(expires);
            CREATE TABLE IF NOT EXISTS route_passwords(
                host TEXT PRIMARY KEY,
                hash TEXT NOT NULL,
                set_by TEXT NOT NULL,
                updated_at INTEGER NOT NULL,
                generation INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS oidc_pending(
                state_hash TEXT PRIMARY KEY,
                nonce TEXT NOT NULL,
                verifier TEXT NOT NULL,
                next TEXT NOT NULL,
                created INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS meta(k TEXT PRIMARY KEY, v TEXT NOT NULL);",
        )?;
        Ok(Store { c: Mutex::new(c) })
    }

    fn db(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.c.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A new session for `account`; the cookie to give the browser.
    pub fn create(&self, account: &str, email: &str, method: &str, now: i64) -> rusqlite::Result<String> {
        let token = super::random_hex(32);
        self.db().execute(
            "INSERT INTO sessions(id_hash, account, email, created, last_seen, expires, method) VALUES (?1, ?2, ?3, ?4, ?4, ?5, ?6)",
            params![super::sha256_hex(&token), account, email, now, now + IDLE.min(ABSOLUTE), method],
        )?;
        Ok(token)
    }

    /// Who `token` signs in, sliding its expiry on; an expired row goes.
    pub fn lookup(&self, token: &str, now: i64) -> Option<Session> {
        if token.is_empty() || token.len() > 128 {
            return None;
        }
        let id = super::sha256_hex(token);
        let c = self.db();
        let row = c
            .query_row("SELECT account, email, method, created, last_seen, expires FROM sessions WHERE id_hash = ?1", params![id], |r| {
                Ok((Session { account: r.get(0)?, email: r.get(1)?, method: r.get(2)? }, r.get::<_, i64>(3)?, r.get::<_, i64>(4)?, r.get::<_, i64>(5)?))
            })
            .optional()
            .ok()
            .flatten()?;
        let (s, created, last_seen, expires) = row;
        if expires <= now || created + ABSOLUTE <= now {
            let _ = c.execute("DELETE FROM sessions WHERE id_hash = ?1", params![id]);
            return None;
        }
        if now - last_seen >= TOUCH {
            let _ = c.execute("UPDATE sessions SET last_seen = ?2, expires = ?3 WHERE id_hash = ?1", params![id, now, (now + IDLE).min(created + ABSOLUTE)]);
        }
        Some(s)
    }

    /// Sign-out: the row goes, so the cookie is worth nothing even if kept.
    pub fn delete(&self, token: &str) {
        let _ = self.db().execute("DELETE FROM sessions WHERE id_hash = ?1", params![super::sha256_hex(token)]);
    }

    /// Every expired session and abandoned provider sign-in.
    pub fn purge(&self, now: i64) -> usize {
        let c = self.db();
        let a = c.execute("DELETE FROM sessions WHERE expires <= ?1 OR created + ?2 <= ?1", params![now, ABSOLUTE]).unwrap_or(0);
        let b = c.execute("DELETE FROM oidc_pending WHERE created + ?2 <= ?1", params![now, PENDING]).unwrap_or(0);
        a + b
    }

    // ── page passwords ──

    /// Set (argon2id) or, with an empty password, remove `host`'s password.
    /// Every change moves the generation on, which ends every cookie the old
    /// password gave.
    pub fn set_password(&self, host: &str, password: &str, by: &str, now: i64) -> Result<(), String> {
        if password.is_empty() {
            self.db().execute("DELETE FROM route_passwords WHERE host = ?1", params![host]).map_err(|e| e.to_string())?;
            return Ok(());
        }
        if password.len() < 8 || password.len() > 1024 {
            return Err("a page password is 8 to 1024 characters".into());
        }
        let hash = hash_password(password)?;
        self.db()
            .execute(
                "INSERT INTO route_passwords(host, hash, set_by, updated_at, generation) VALUES (?1, ?2, ?3, ?4, 1)
                 ON CONFLICT(host) DO UPDATE SET hash = excluded.hash, set_by = excluded.set_by, updated_at = excluded.updated_at,
                     generation = route_passwords.generation + 1",
                params![host, hash, by, now],
            )
            .map_err(|e| e.to_string())?;
        Ok(())
    }

    /// `host`'s password hash and generation, when it has one.
    pub fn password(&self, host: &str) -> Option<(String, i64)> {
        self.db().query_row("SELECT hash, generation FROM route_passwords WHERE host = ?1", params![host], |r| Ok((r.get(0)?, r.get(1)?))).optional().ok().flatten()
    }

    // ── provider sign-ins under way ──

    pub fn put_pending(&self, state: &str, p: &Pending, now: i64) -> rusqlite::Result<()> {
        self.db()
            .execute(
                "INSERT INTO oidc_pending(state_hash, nonce, verifier, next, created) VALUES (?1, ?2, ?3, ?4, ?5)",
                params![super::sha256_hex(state), p.nonce, p.verifier, p.next, now],
            )
            .map(|_| ())
    }

    /// The sign-in `state` started, once: the row goes as it is read, so a
    /// code cannot be traded twice through it.
    pub fn take_pending(&self, state: &str, now: i64) -> Option<Pending> {
        let id = super::sha256_hex(state);
        let c = self.db();
        let row = c
            .query_row("SELECT nonce, verifier, next, created FROM oidc_pending WHERE state_hash = ?1", params![id], |r| {
                Ok((Pending { nonce: r.get(0)?, verifier: r.get(1)?, next: r.get(2)? }, r.get::<_, i64>(3)?))
            })
            .optional()
            .ok()
            .flatten();
        let _ = c.execute("DELETE FROM oidc_pending WHERE state_hash = ?1", params![id]);
        let (p, created) = row?;
        (created + PENDING > now).then_some(p)
    }

    /// The page-password cookies' signing key: made once, kept in the file so
    /// a restart does not sign everyone out of every page.
    pub fn cookie_key(&self) -> rusqlite::Result<Vec<u8>> {
        let c = self.db();
        if let Some(v) = c.query_row("SELECT v FROM meta WHERE k = 'cookie-key'", [], |r| r.get::<_, String>(0)).optional()? {
            if let Some(k) = unhex(&v) {
                return Ok(k);
            }
        }
        let v = super::random_hex(32);
        c.execute("INSERT OR REPLACE INTO meta(k, v) VALUES ('cookie-key', ?1)", params![v])?;
        Ok(unhex(&v).unwrap_or_default())
    }
}

fn unhex(s: &str) -> Option<Vec<u8>> {
    (s.len() % 2 == 0 && s.len() >= 32).then(|| (0..s.len()).step_by(2).map(|i| u8::from_str_radix(&s[i..i + 2], 16).ok()).collect::<Option<Vec<u8>>>()).flatten()
}

/// argon2id with the crate's defaults (19 MiB, 2 passes: OWASP's minimum),
/// as a PHC string that carries its own salt and parameters.
pub fn hash_password(password: &str) -> Result<String, String> {
    use argon2::password_hash::{PasswordHasher, SaltString};
    let salt_bytes = {
        let h = super::random_hex(16);
        (0..32).step_by(2).map(|i| u8::from_str_radix(&h[i..i + 2], 16).unwrap_or(0)).collect::<Vec<u8>>()
    };
    let salt = SaltString::encode_b64(&salt_bytes).map_err(|e| e.to_string())?;
    argon2::Argon2::default().hash_password(password.as_bytes(), &salt).map(|h| h.to_string()).map_err(|e| e.to_string())
}

pub fn verify_password(password: &str, phc: &str) -> bool {
    use argon2::password_hash::{PasswordHash, PasswordVerifier};
    PasswordHash::new(phc).is_ok_and(|h| h.algorithm.as_str() == "argon2id" && argon2::Argon2::default().verify_password(password.as_bytes(), &h).is_ok())
}

/// The server's store: opened on first use at `super::db_path()`. None when
/// it will not open - and then nobody is signed in, rather than everyone.
pub fn live() -> Option<&'static Store> {
    static LIVE: OnceLock<Option<Store>> = OnceLock::new();
    LIVE.get_or_init(|| {
        let p = super::db_path();
        Store::open(&p).map_err(|e| eprintln!("multiuser: sign-ins unavailable - {}: {e}", p.display())).ok()
    })
    .as_ref()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) fn temp_store(tag: &str) -> (Store, std::path::PathBuf) {
        let p = std::env::temp_dir().join(format!("cove-auth-{tag}-{}-{:?}.db", std::process::id(), std::thread::current().id()));
        for ext in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{ext}", p.display()));
        }
        (Store::open(&p).unwrap(), p)
    }

    #[test]
    fn the_file_holds_a_hash_never_the_cookie() {
        let (s, p) = temp_store("hash");
        let token = s.create("ann", "", "pam", 1000).unwrap();
        assert_eq!(token.len(), 64);
        let c = Connection::open(&p).unwrap();
        let stored: String = c.query_row("SELECT id_hash FROM sessions", [], |r| r.get(0)).unwrap();
        assert_eq!(stored, crate::server::auth::sha256_hex(&token));
        assert_ne!(stored, token);
        // The hash itself signs no one in.
        assert!(s.lookup(&stored, 1001).is_none());
        assert_eq!(s.lookup(&token, 1001).map(|x| x.account), Some("ann".into()));
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&p).unwrap().permissions().mode() & 0o777, 0o600);
    }

    #[test]
    fn sessions_slide_then_end() {
        let (s, _) = temp_store("slide");
        let t = s.create("ann", "ann@example.org", "oidc", 0).unwrap();
        // Used within the idle window: it carries on, again and again.
        let mut at = 0;
        for _ in 0..5 {
            at += IDLE - 60;
            assert!(s.lookup(&t, at).is_some(), "used at {at}");
        }
        // Unused for longer than IDLE: gone, and the row with it.
        assert!(s.lookup(&t, at + IDLE + 1).is_none());
        assert!(s.lookup(&t, at).is_none());
        // Used all the time, still ends at ABSOLUTE.
        let t2 = s.create("bob", "", "pam", 0).unwrap();
        let mut at = 0;
        while at < ABSOLUTE - IDLE {
            at += 3600;
            assert!(s.lookup(&t2, at).is_some());
        }
        assert!(s.lookup(&t2, ABSOLUTE).is_none());
    }

    #[test]
    fn sign_out_and_purge() {
        let (s, _) = temp_store("out");
        let t = s.create("ann", "", "pam", 0).unwrap();
        s.delete(&t);
        assert!(s.lookup(&t, 1).is_none());
        let _old = s.create("old", "", "pam", 0).unwrap();
        let new = s.create("new", "", "pam", IDLE).unwrap();
        assert_eq!(s.purge(IDLE + 1), 1);
        assert!(s.lookup(&new, IDLE + 2).is_some());
    }

    #[test]
    fn sessions_survive_reopening_the_file() {
        let (s, p) = temp_store("reopen");
        let t = s.create("ann", "", "pam", 100).unwrap();
        drop(s);
        let again = Store::open(&p).unwrap();
        assert_eq!(again.lookup(&t, 200).map(|x| x.account), Some("ann".into()));
    }

    #[test]
    fn pending_sign_ins_are_taken_once() {
        let (s, _) = temp_store("pending");
        let p = Pending { nonce: "n".into(), verifier: "v".into(), next: "/".into() };
        s.put_pending("state1", &p, 0).unwrap();
        assert!(s.take_pending("other", 1).is_none());
        assert_eq!(s.take_pending("state1", 1), Some(p.clone()));
        assert!(s.take_pending("state1", 2).is_none());
        s.put_pending("state2", &p, 0).unwrap();
        assert!(s.take_pending("state2", PENDING).is_none(), "too late");
    }

    #[test]
    fn page_passwords_are_argon2id_and_generations_move() {
        let (s, _) = temp_store("pw");
        assert!(s.set_password("a.example.org", "short", "ann", 0).is_err());
        s.set_password("a.example.org", "correct horse", "ann", 0).unwrap();
        let (h, g1) = s.password("a.example.org").unwrap();
        assert!(h.starts_with("$argon2id$"), "{h}");
        assert!(!h.contains("correct horse"));
        assert!(verify_password("correct horse", &h));
        assert!(!verify_password("correct hors", &h));
        assert!(!verify_password("correct horse", "$pbkdf2-sha256$i=1$c2FsdA$aGFzaA"));
        s.set_password("a.example.org", "battery staple", "ann", 1).unwrap();
        let (h2, g2) = s.password("a.example.org").unwrap();
        assert_eq!(g2, g1 + 1);
        assert!(!verify_password("correct horse", &h2));
        s.set_password("a.example.org", "", "ann", 2).unwrap();
        assert!(s.password("a.example.org").is_none());
    }

    #[test]
    fn the_cookie_key_is_kept() {
        let (s, p) = temp_store("key");
        let k = s.cookie_key().unwrap();
        assert_eq!(k.len(), 32);
        assert_eq!(s.cookie_key().unwrap(), k);
        drop(s);
        assert_eq!(Store::open(&p).unwrap().cookie_key().unwrap(), k);
    }
}

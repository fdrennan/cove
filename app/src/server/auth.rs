//! Who may see each name a `cove multiuser` box serves (docs/replace-ndexr-repo.md
//! step 5, 2026-12-01). On the platform, nginx `auth_request` asks the
//! ndexr-auth container, which reads Postgres; a box with nothing but CVMFS
//! has neither, so Cove decides itself:
//!
//!   store     sessions and page passwords in SQLite, $COVE_STATE_DIR/auth.db
//!             (/var/lib/cove/auth.db), apart from routes.db: routes are
//!             rebuilt from the projects on disk, sign-ins are not. A session
//!             row holds the SHA-256 of its cookie, never the cookie, so a
//!             copy of the file (a Litestream replica, a backup) signs no one
//!             in. Sessions survive a restart of the server.
//!   access    a project's level (.cove/app.env APP_ACCESS): public,
//!             signed_in, owner, admin or password, and who passes each one.
//!   oidc      sign-in through an OpenID Connect provider beside the
//!             machine's passwords (PAM): the authorization-code flow with
//!             PKCE, state and nonce, the ID token's signature checked
//!             against the provider's published keys.
//!   password  a page password per project: argon2id in auth.db, then a
//!             signed cookie for that one name.
//!
//! What stays as it was: `auth = proxy` (cove.ndexr.io behind nginx, which
//! names the person with X-Remote-User and the proxy's key) decides who is
//! signed in exactly as before; the levels apply to projects at their own
//! names (routes.rs) in every mode.
//!
//! Trying it without touching the live server: `server/multiuser/harness.rs`
//! (an ignored test) serves the real request path on a loopback port with
//! its own state folder.

use std::path::PathBuf;

pub(crate) mod access;
pub(crate) mod oidc;
pub(crate) mod password;
pub(crate) mod store;

/// $COVE_STATE_DIR/auth.db, /var/lib/cove/auth.db by default, beside
/// routes.db and sessions.json.
pub fn db_path() -> PathBuf {
    PathBuf::from(std::env::var("COVE_STATE_DIR").unwrap_or_else(|_| "/var/lib/cove".into())).join("auth.db")
}

/// `n` bytes from the system's generator, hex. Every cookie, state, nonce and
/// PKCE verifier comes from here.
pub fn random_hex(n: usize) -> String {
    use ring::rand::SecureRandom;
    let mut b = vec![0u8; n];
    ring::rand::SystemRandom::new().fill(&mut b).expect("the system's random generator");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

pub fn sha256_hex(s: &str) -> String {
    ring::digest::digest(&ring::digest::SHA256, s.as_bytes()).as_ref().iter().map(|x| format!("{x:02x}")).collect()
}

/// Equal without saying where they differ.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |acc, (x, y)| acc | (x ^ y)) == 0
}

pub fn now() -> i64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

const B64URL: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";

/// base64url without padding (RFC 4648 §5), as JWTs and PKCE use it.
pub fn b64url(bytes: &[u8]) -> String {
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |acc, (i, b)| acc | (u32::from(*b) << (16 - 8 * i)));
        for i in 0..=chunk.len() {
            out.push(B64URL[(n >> (18 - 6 * i) & 63) as usize] as char);
        }
    }
    out
}

/// base64url, padding tolerated, anything else refused.
pub fn b64url_decode(s: &str) -> Option<Vec<u8>> {
    let s = s.trim_end_matches('=');
    if s.len() % 4 == 1 {
        return None;
    }
    let mut out = Vec::with_capacity(s.len() * 3 / 4);
    let (mut acc, mut bits) = (0u32, 0u32);
    for c in s.bytes() {
        let v = B64URL.iter().position(|x| *x == c)? as u32;
        acc = (acc << 6) | v;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    // Leftover bits must be zero: one string, one meaning.
    (acc == 0).then_some(out)
}

/// Where a person may be sent after signing in: a path on this same name, or
/// an http(s) address whose host is `domain` or a name under it. Everything
/// a browser could read as another site is refused: `//evil.com`, a
/// backslash (browsers read `\` as `/`), user info (`domain@evil.com`), any
/// percent sign or other character outside a plain host name in the host,
/// and `D.evil.com`.
pub fn return_to_ok(next: &str, domain: &str) -> bool {
    if next.is_empty() || next.len() > 4096 || next.bytes().any(|b| b.is_ascii_control() || b == b'\\' || b == b' ' || b >= 0x80) {
        return false;
    }
    if let Some(rest) = next.strip_prefix('/') {
        // A path here, never a scheme-relative `//host`.
        return !rest.starts_with('/');
    }
    let domain = domain.trim().trim_end_matches('.').to_ascii_lowercase();
    if domain.is_empty() {
        return false;
    }
    let lower = next.to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://")) else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    let host = match authority.rsplit_once(':') {
        Some((h, p)) if !p.is_empty() && p.len() <= 5 && p.bytes().all(|b| b.is_ascii_digit()) => h,
        Some(_) => return false,
        None => authority,
    };
    let plain = !host.is_empty() && host.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'.') && !host.starts_with('.') && !host.contains("..");
    plain && (host == domain || host.ends_with(&format!(".{domain}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64url_round_trips() {
        for n in 0..70 {
            let b: Vec<u8> = (0..n).map(|i| (i * 37 + 11) as u8).collect();
            assert_eq!(b64url_decode(&b64url(&b)).unwrap(), b);
        }
        assert_eq!(b64url(b"\xfb\xff"), "-_8");
        assert!(b64url_decode("a+b/").is_none());
        assert!(b64url_decode("abcde").is_none());
        // Trailing bits that are not zero would give two spellings of one value.
        assert!(b64url_decode("AB").is_none());
        assert!(b64url_decode("AA").is_some());
    }

    #[test]
    fn return_to_stays_under_the_domain() {
        let d = "example.org";
        for ok in ["/", "/a/b?c=d#e", "https://example.org/", "https://app.example.org/x?y", "http://app.example.org:8443/", "HTTPS://App.Example.org/"] {
            assert!(return_to_ok(ok, d), "{ok} should be allowed");
        }
        for bad in [
            "",
            "//evil.com",
            "//evil.com/x",
            "/\\evil.com",
            "\\\\evil.com",
            "https://evil.com",
            "https://evil.com/https://example.org",
            "https://example.org.evil.com/",
            "https://example.orgevil.com",
            "https://notexample.org/",
            "https://example.org@evil.com/",
            "https://evil.com\\@app.example.org/",
            "https://evil.com#.example.org",
            "https://evil.com?.example.org",
            "https://evil%2ecom.example.org/",
            "https://%65vil.com/",
            "https://evil.com%2f.example.org/",
            "https://app.example.org:x/",
            "https://app.example.org:/",
            "https://.example.org/",
            "https://a..example.org/",
            "javascript:alert(1)//example.org",
            "data:text/html,x",
            "ftp://app.example.org/",
            "https://app.example.org/\r\nSet-Cookie: x=y",
            "https:/evil.com",
            "https:evil.com",
            "https://ex\u{0430}mple.org/",
            " https://example.org/",
        ] {
            assert!(!return_to_ok(bad, d), "{bad:?} should be refused");
        }
        assert!(!return_to_ok("https://example.org/", ""));
    }
}

//! A project's page password (APP_ACCESS=password): the form, the check,
//! and the cookie that lets the browser back in for `TTL`.
//!
//! The cookie is `cove_pw=<expires>.<generation>.<mac>` on that one name
//! (no Domain), where the MAC is HMAC-SHA256 over the name, the expiry and
//! the password's generation, keyed by auth.db's cookie key. So it opens only
//! the name it was given for, ends on time, ends when the owner changes the
//! password, and cannot be made without the key.
//!
//! Wrong guesses are limited per name and per client address (5 each ten
//! minutes from one address, 50 from all) and each costs most of a second.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

pub const COOKIE: &str = "cove_pw";
pub const TTL: i64 = 12 * 3600;
const PER_CLIENT: u32 = 5;
const PER_HOST: u32 = 50;
const WINDOW: Duration = Duration::from_secs(600);

fn mac_input(host: &str, expires: i64, generation: i64) -> String {
    format!("cove-page-password/v1|{host}|{expires}|{generation}")
}

/// The cookie's value for `host`.
pub fn cookie_value(key: &[u8], host: &str, generation: i64, now: i64) -> String {
    let expires = now + TTL;
    let k = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
    let tag = ring::hmac::sign(&k, mac_input(host, expires, generation).as_bytes());
    format!("{expires}.{generation}.{}", super::b64url(tag.as_ref()))
}

/// Whether `value` opens `host` now, its password at `generation`.
pub fn cookie_ok(key: &[u8], host: &str, generation: i64, value: &str, now: i64) -> bool {
    let mut parts = value.splitn(3, '.');
    let (Some(e), Some(g), Some(m)) = (parts.next(), parts.next(), parts.next()) else { return false };
    let (Ok(expires), Ok(g)) = (e.parse::<i64>(), g.parse::<i64>()) else { return false };
    let Some(tag) = super::b64url_decode(m) else { return false };
    if g != generation || expires <= now || expires > now + TTL {
        return false;
    }
    let k = ring::hmac::Key::new(ring::hmac::HMAC_SHA256, key);
    ring::hmac::verify(&k, mac_input(host, expires, g).as_bytes(), &tag).is_ok()
}

/// Failed tries: (count, window start) per (name, client) and per name.
static TRIES: Mutex<Option<HashMap<String, (u32, Instant)>>> = Mutex::new(None);

fn over(map: &mut HashMap<String, (u32, Instant)>, k: &str, limit: u32) -> bool {
    map.get(k).is_some_and(|(n, at)| at.elapsed() < WINDOW && *n >= limit)
}

/// Whether another try is allowed now.
pub fn may_try(host: &str, client: &str) -> bool {
    let mut g = TRIES.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    m.retain(|_, (_, at)| at.elapsed() < WINDOW);
    !over(m, &format!("{host} {client}"), PER_CLIENT) && !over(m, host, PER_HOST)
}

pub fn failed(host: &str, client: &str) {
    let mut g = TRIES.lock().unwrap_or_else(|e| e.into_inner());
    let m = g.get_or_insert_with(HashMap::new);
    for k in [format!("{host} {client}"), host.to_owned()] {
        let e = m.entry(k).or_insert((0, Instant::now()));
        if e.1.elapsed() >= WINDOW {
            *e = (0, Instant::now());
        }
        e.0 += 1;
    }
}

/// A good password clears that client's count (not the name's).
pub fn succeeded(host: &str, client: &str) {
    if let Some(m) = TRIES.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        m.remove(&format!("{host} {client}"));
    }
}

/// The form's body. `next` is a path on this name.
pub fn form(host: &str, msg: &str, next: &str, esc: impl Fn(&str) -> String) -> String {
    let err = if msg.is_empty() { String::new() } else { format!("<p class=err>{}</p>", esc(msg)) };
    format!(
        "<form class=box method=post action=/__cove/password><b>{}</b><p class=mute>This page has a password.</p>{err}<input type=hidden name=next value=\"{}\"><label>Password<input name=password type=password autocomplete=current-password autofocus required></label><button>Open</button></form>",
        esc(host),
        esc(next)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &[u8] = b"0123456789abcdef0123456789abcdef";

    #[test]
    fn the_cookie_opens_one_name_until_it_ends() {
        let v = cookie_value(KEY, "a.example.org", 3, 1000);
        assert!(cookie_ok(KEY, "a.example.org", 3, &v, 1001));
        assert!(!cookie_ok(KEY, "b.example.org", 3, &v, 1001), "another name");
        assert!(!cookie_ok(KEY, "a.example.org", 4, &v, 1001), "password changed");
        assert!(!cookie_ok(KEY, "a.example.org", 3, &v, 1000 + TTL), "expired");
        assert!(!cookie_ok(b"another key, another server.....", "a.example.org", 3, &v, 1001), "another key");
        // Moving the expiry on breaks the MAC; a far expiry is refused anyway.
        let (_, rest) = v.split_once('.').unwrap();
        assert!(!cookie_ok(KEY, "a.example.org", 3, &format!("{}.{rest}", 1000 + TTL + 5000), 1001));
        for junk in ["", "1.2", "x.3.abc", "99999999999.3.", "2000.3.!!!!"] {
            assert!(!cookie_ok(KEY, "a.example.org", 3, junk, 1001), "{junk:?}");
        }
    }

    #[test]
    fn wrong_guesses_are_limited() {
        let host = "limit.example.org";
        for _ in 0..PER_CLIENT {
            assert!(may_try(host, "198.51.100.1"));
            failed(host, "198.51.100.1");
        }
        assert!(!may_try(host, "198.51.100.1"));
        // Another address still may, until the name's own limit.
        assert!(may_try(host, "198.51.100.2"));
        for i in 0..PER_HOST {
            failed(host, &format!("203.0.113.{i}"));
        }
        assert!(!may_try(host, "198.51.100.3"));
        assert!(may_try("other.example.org", "198.51.100.1"));
    }

    #[test]
    fn the_form_escapes() {
        let f = form("<a>", "bad \"x\"", "/p?q=\"><script>", |s| s.replace('<', "&lt;").replace('"', "&quot;"));
        assert!(!f.contains("<script>") && !f.contains("<a>"));
    }
}

//! Postgres settings the way the ndexr CLI finds them
//! (ndexr.ndexr.io crate/src/utils/env_loader.rs + db.rs): the process
//! environment first, then `.env.local`, then `.env`, from the first directory
//! upward from the working directory that has them. Container hostnames
//! (`postgres`, `pgbouncer`) do not resolve on the host, so they become
//! 127.0.0.1, as scripts/new-rust-app.sh does for R.

use std::collections::HashMap;
use std::path::PathBuf;

fn parse(text: &str, into: &mut HashMap<String, String>) {
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let line = line.strip_prefix("export ").unwrap_or(line);
        if let Some((k, v)) = line.split_once('=') {
            let v = v.trim().trim_matches('"').trim_matches('\'');
            into.entry(k.trim().to_owned()).or_insert_with(|| v.to_owned());
        }
    }
}

fn files() -> HashMap<String, String> {
    let mut out = HashMap::new();
    // The platform checkout's, wherever Cove was started from.
    let mut dir: Option<PathBuf> = Some(crate::host::platform_root());
    while let Some(d) = dir {
        let (local, base) = (d.join(".env.local"), d.join(".env"));
        if base.is_file() {
            // .env.local first: or_insert keeps the first value seen.
            for f in [local, base] {
                if let Ok(t) = std::fs::read_to_string(f) {
                    parse(&t, &mut out);
                }
            }
            break;
        }
        dir = d.parent().map(PathBuf::from);
    }
    out
}

/// A libpq-style connection string. `MESSENGER_DB_URL` overrides everything.
pub fn pg_config() -> String {
    if let Ok(url) = std::env::var("MESSENGER_DB_URL") {
        return url;
    }
    let f = files();
    let get = |k: &str, d: &str| std::env::var(k).ok().or_else(|| f.get(k).cloned()).unwrap_or_else(|| d.to_owned());
    // Direct to Postgres, not pgbouncer: the feed holds a couple of long-lived connections and
    // prepared statements do not survive a transaction pool.
    let mut host = get("POSTGRES_DIRECT_HOST", "");
    let mut port = get("POSTGRES_DIRECT_PORT", "");
    if host.is_empty() {
        host = get("POSTGRES_HOST", "127.0.0.1");
        port = get("POSTGRES_PORT", "5432");
    }
    if matches!(host.as_str(), "postgres" | "pgbouncer") {
        host = "127.0.0.1".into();
    }
    if port.is_empty() {
        port = "5432".into();
    }
    let q = |s: String| format!("'{}'", s.replace('\\', "\\\\").replace('\'', "\\'"));
    format!(
        "host={} port={} user={} password={} dbname={} connect_timeout=5 application_name=messenger.ndexr.io",
        q(host),
        q(port),
        q(get("POSTGRES_USER", "postgres")),
        q(get("POSTGRES_PASSWORD", "")),
        q(get("POSTGRES_DB", "ndexr"))
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn first_value_wins() {
        let mut m = HashMap::new();
        parse("A=1\n# c\nexport B=\"two\"\nA=3\n", &mut m);
        assert_eq!(m["A"], "1");
        assert_eq!(m["B"], "two");
    }
}

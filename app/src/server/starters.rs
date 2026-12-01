//! Which starters people who are not admins may begin a project with, on a
//! Cove server people sign in to (operator, 2026-12-01: "to accommodate
//! increased traffic on ndexr ... logged in users only being able to start with
//! a react site ... admins through cove they should be able to have somewhere
//! to set the frameworks non privileged users can access"). api.rs
//! `StarterPolicy` is the rule; this is where the server keeps it and checks it.
//!
//! Kept in /etc/cove/starters.json, `{"allowed": ["node-site", ...]}`, written by
//! this (root) server when an admin saves the list in Cove. No file: no limit -
//! a self-hosted Cove starts open, and its admins choose.
//!
//! Checked here, not in the person's session: the session runs as the person,
//! and a limit it could edit would be none. CreateDomain and ConvertDomain are
//! refused before they reach it; the MCP connector comes through the same door.

use std::path::PathBuf;

use crate::api::StarterPolicy;
use crate::project::starters;

fn file() -> PathBuf {
    std::env::var_os("COVE_STARTERS_FILE").map_or_else(|| PathBuf::from("/etc/cove/starters.json"), PathBuf::from)
}

/// The list as kept: None when there is no limit (no file, or `allowed` absent).
pub fn allowed() -> Option<Vec<String>> {
    let text = std::fs::read_to_string(file()).ok()?;
    let v: serde_json::Value = serde_json::from_str(&text).ok()?;
    Some(v.get("allowed")?.as_array()?.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect())
}

pub fn policy(admin: bool) -> StarterPolicy {
    StarterPolicy { allowed: allowed(), admin, server: true }
}

/// Every starter a person can pick (the explorer's rows), so a saved list names
/// only real ones.
pub fn known() -> Vec<&'static str> {
    let mut v: Vec<&str> = starters::CATEGORIES.iter().flat_map(|c| c.ways.iter()).filter_map(|w| w.starter).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Save the list (None lifts the limit). Unknown ids are refused, not dropped:
/// a typo would otherwise shut everyone out of the one framework meant.
pub fn set(allowed: Option<&[String]>) -> Result<StarterPolicy, String> {
    let path = file();
    match allowed {
        None => match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot remove {}: {e}", path.display())),
        },
        Some(list) => {
            let known = known();
            if let Some(bad) = list.iter().find(|s| !known.contains(&s.as_str())) {
                return Err(format!("no starter is called {bad}"));
            }
            let mut list: Vec<&str> = list.iter().map(String::as_str).collect();
            list.sort_unstable();
            list.dedup();
            let text = serde_json::to_string_pretty(&serde_json::json!({ "allowed": list })).map_err(|e| e.to_string())? + "\n";
            let tmp = path.with_extension("json.new");
            std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &path)).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
        }
    }
    Ok(policy(true))
}

/// The starter a CreateDomain will lay, as host.rs resolves it: an empty one
/// is the older client's choice, read from `rust`.
pub fn resolved(starter: &str, rust: bool) -> &str {
    match starter {
        "" if rust => starters::RUST_APP,
        "" => starters::SHINY_CHAOS,
        s => s,
    }
}

/// Why `starter` is refused to a person who is not an admin; None = allowed.
pub fn refusal(p: &StarterPolicy, starter: &str) -> Option<String> {
    if p.allows(starter) {
        return None;
    }
    let mut names: Vec<&str> = starters::CATEGORIES.iter().flat_map(|c| c.ways.iter()).filter(|w| w.starter.is_some_and(|s| p.allows(s))).map(|w| w.framework).collect();
    names.dedup();
    names.sort_unstable();
    names.dedup();
    Some(if names.is_empty() {
        "this server's admins have not opened any framework for new projects yet".into()
    } else {
        format!("on this server new projects start with {}; an admin can open more, and a Cove server of your own has no limit", names.join(", "))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_file_round_trip() {
        let dir = std::env::temp_dir().join(format!("cove-starters-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_var("COVE_STARTERS_FILE", dir.join("starters.json"));
        assert_eq!(allowed(), None, "no file, no limit");
        assert!(set(Some(&["no-such-starter".to_owned()])).is_err(), "unknown ids are refused");
        let react = vec![starters::NODE_SITE.to_owned(), "node-blank-react".to_owned()];
        set(Some(&react)).unwrap();
        let p = policy(false);
        assert!(p.limits());
        assert!(p.allows(starters::NODE_SITE) && p.allows("node-blank-react"));
        assert!(!p.allows(starters::SHINY_CHAOS));
        assert!(refusal(&p, resolved("", false)).is_some(), "an old client's empty starter is Shiny, refused");
        assert!(refusal(&policy(true), starters::SHINY_CHAOS).is_none(), "admins start anything");
        set(None).unwrap();
        assert_eq!(allowed(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

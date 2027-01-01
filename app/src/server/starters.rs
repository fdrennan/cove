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
//! `"unrestricted": ["username", ...]` (optional) names people the limit does
//! not apply to: they start and convert with any framework, as an admin would,
//! and are no admin for anything else (operator, 2026-12-01: a family member
//! given every framework, not admin - admins act as anyone and open every
//! domain). Only `policy` reads it; is_admin never does.
//!
//! Checked here, not in the person's session: the session runs as the person,
//! and a limit it could edit would be none. CreateDomain and ConvertDomain are
//! refused before they reach it; the MCP connector comes through the same door.

use std::path::PathBuf;

use crate::api::StarterPolicy;
use crate::project::starters;
use crate::server::multiuser::valid_user;

fn file() -> PathBuf {
    std::env::var_os("COVE_STARTERS_FILE").map_or_else(|| PathBuf::from("/etc/cove/starters.json"), PathBuf::from)
}

/// The file as kept. `allowed` None: no limit (no file, or `allowed` absent).
#[derive(Default)]
struct Kept {
    allowed: Option<Vec<String>>,
    unrestricted: Vec<String>,
}

fn strings(v: &serde_json::Value, key: &str) -> Option<Vec<String>> {
    Some(v.get(key)?.as_array()?.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect())
}

fn read() -> Kept {
    let Some(v) = std::fs::read_to_string(file()).ok().and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok()) else {
        return Kept::default();
    };
    Kept {
        allowed: strings(&v, "allowed"),
        unrestricted: strings(&v, "unrestricted").unwrap_or_default().into_iter().filter(|u| valid_user(u)).collect(),
    }
}

#[cfg(test)]
/// The list as kept: None when there is no limit (no file, or `allowed` absent).
pub fn allowed() -> Option<Vec<String>> {
    read().allowed
}

#[cfg(test)]
/// The people the limit does not apply to.
pub fn unrestricted() -> Vec<String> {
    read().unrestricted
}

/// What `user` may start. `admin` is the server's own judgement (is_admin, the
/// ndexr admin check); the `unrestricted` list only lifts the starter limit.
pub fn policy(user: &str, admin: bool) -> StarterPolicy {
    let k = read();
    StarterPolicy {
        unrestricted: !admin && k.unrestricted.iter().any(|u| u == user),
        unrestricted_users: admin.then_some(k.unrestricted),
        allowed: k.allowed,
        admin,
        server: true,
        under: (!admin && crate::server::has_platform() && valid_user(user)).then(|| format!("{user}.ndexr.io")),
    }
}

/// Why `host` is refused as a new project's name; None = allowed. With
/// `p.under` set, a name goes under it or under one of the person's `own`
/// domains: a name straight under ndexr.io was taken from the platform's
/// namespace, then never published (fire-indicators, 2026-12-01).
pub fn misplaced(p: &StarterPolicy, host: &str, own: &[String]) -> Option<String> {
    let under = p.under.as_deref()?;
    let host = host.trim().trim_end_matches('.').to_ascii_lowercase();
    let below = |d: &str| host.len() > d.len() + 1 && host.ends_with(d) && host.as_bytes()[host.len() - d.len() - 1] == b'.';
    if below(under) || own.iter().any(|d| below(d)) {
        return None;
    }
    // Their own address, a new person's first try (2027-01-01): "mel.mel.ndexr.io"
    // is no help to someone who typed mel.ndexr.io.
    if host == under {
        return Some(format!("{under} is your own domain, and a new project goes under it - like my-app.{under}"));
    }
    let name = host.split('.').next().unwrap_or("");
    Some(format!("new projects go under your own domain - {name}.{under}"))
}

/// Every starter a person can pick (the explorer's rows), so a saved list names
/// only real ones.
pub fn known() -> Vec<&'static str> {
    let mut v: Vec<&str> = starters::CATEGORIES.iter().flat_map(|c| c.ways.iter()).filter_map(|w| w.starter).collect();
    v.sort_unstable();
    v.dedup();
    v
}

/// Save the list (None lifts the limit) and, when given, the people it does
/// not apply to (None keeps them as they are). Unknown ids and names that are
/// not usernames are refused, not dropped: a typo would otherwise shut
/// everyone out of the one framework meant.
pub fn set(allowed: Option<&[String]>, unrestricted: Option<&[String]>) -> Result<StarterPolicy, String> {
    let path = file();
    let unrestricted: Vec<String> = match unrestricted {
        None => read().unrestricted,
        Some(list) => {
            if let Some(bad) = list.iter().find(|u| !valid_user(u)) {
                return Err(format!("{bad} is not a username"));
            }
            let mut v = list.to_vec();
            v.sort_unstable();
            v.dedup();
            v
        }
    };
    let mut kept = serde_json::Map::new();
    if let Some(list) = allowed {
        let known = known();
        if let Some(bad) = list.iter().find(|s| !known.contains(&s.as_str())) {
            return Err(format!("no starter is called {bad}"));
        }
        let mut list: Vec<&str> = list.iter().map(String::as_str).collect();
        list.sort_unstable();
        list.dedup();
        kept.insert("allowed".into(), serde_json::json!(list));
    }
    if !unrestricted.is_empty() {
        kept.insert("unrestricted".into(), serde_json::json!(unrestricted));
    }
    if kept.is_empty() {
        match std::fs::remove_file(&path) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("cannot remove {}: {e}", path.display())),
        }
    } else {
        let text = serde_json::to_string_pretty(&serde_json::Value::Object(kept)).map_err(|e| e.to_string())? + "\n";
        let tmp = path.with_extension("json.new");
        std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &path)).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    }
    Ok(policy("", true))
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

    // One test: COVE_STARTERS_FILE is process-wide, and tests run in threads.
    /// A non-admin's new project goes under <username>.ndexr.io (operator,
    /// 2026-12-02: Emma made fire-indicators.ndexr.io and it 500'd).
    #[test]
    fn new_projects_go_under_the_persons_own_domain() {
        let p = crate::api::StarterPolicy { under: Some("emmaarcheyea.ndexr.io".into()), ..Default::default() };
        let own = vec!["emma.example.org".to_owned()];
        assert_eq!(misplaced(&p, "fire-indicators.ndexr.io", &own).as_deref(), Some("new projects go under your own domain - fire-indicators.emmaarcheyea.ndexr.io"));
        assert!(misplaced(&p, "fire-indicators.emmaarcheyea.ndexr.io", &own).is_none());
        assert!(misplaced(&p, "Fire-Indicators.EmmaArcheyea.ndexr.io.", &own).is_none());
        assert!(misplaced(&p, "maps.emma.example.org", &own).is_none(), "under a domain of hers");
        assert_eq!(misplaced(&p, "emmaarcheyea.ndexr.io", &own).as_deref(), Some("emmaarcheyea.ndexr.io is your own domain, and a new project goes under it - like my-app.emmaarcheyea.ndexr.io"));
        assert!(misplaced(&p, "xemmaarcheyea.ndexr.io", &own).is_some(), "a suffix that is not a label boundary");
        assert!(misplaced(&p, "fire.someoneelse.ndexr.io", &own).is_some());
        // An admin's policy has no `under`: any name.
        assert!(misplaced(&crate::api::StarterPolicy::default(), "fire-indicators.ndexr.io", &own).is_none());
    }

    #[test]
    fn policy_file_round_trip() {
        let dir = std::env::temp_dir().join(format!("cove-starters-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("starters.json");
        std::env::set_var("COVE_STARTERS_FILE", &path);
        assert_eq!(allowed(), None, "no file, no limit");
        assert!(!policy("someone", false).limits(), "no file, nobody limited");
        assert!(set(Some(&["no-such-starter".to_owned()]), None).is_err(), "unknown ids are refused");
        let react = vec![starters::NODE_SITE.to_owned(), "node-blank-react".to_owned()];
        set(Some(&react), None).unwrap();
        let p = policy("someone", false);
        assert!(p.limits());
        assert!(p.allows(starters::NODE_SITE) && p.allows("node-blank-react"));
        assert!(!p.allows(starters::SHINY_CHAOS));
        assert!(refusal(&p, resolved("", false)).is_some(), "an old client's empty starter is Shiny, refused");
        assert!(refusal(&policy("drennanfreddy", true), starters::SHINY_CHAOS).is_none(), "admins start anything");

        // Where new projects go.
        let emma = StarterPolicy { under: Some("emmaarcheyea.ndexr.io".into()), ..Default::default() };
        let own = ["emma.ndexr.io".to_owned()];
        assert_eq!(misplaced(&emma, "fire-indicators.emmaarcheyea.ndexr.io", &own), None);
        assert_eq!(misplaced(&emma, "x.lenses.emmaarcheyea.ndexr.io", &own), None);
        assert_eq!(misplaced(&emma, "x.emma.ndexr.io", &own), None, "under a domain of their own");
        assert_eq!(misplaced(&emma, "fire-indicators.ndexr.io", &own).as_deref(), Some("new projects go under your own domain - fire-indicators.emmaarcheyea.ndexr.io"));
        assert!(misplaced(&emma, "emmaarcheyea.ndexr.io", &own).is_some(), "the domain itself is not below it");
        assert!(misplaced(&emma, "xemmaarcheyea.ndexr.io", &own).is_some(), "a label boundary, not a suffix");
        assert!(misplaced(&emma, "x.koodle.io", &own).is_some());
        assert_eq!(misplaced(&StarterPolicy { admin: true, ..Default::default() }, "x.ndexr.io", &[]), None, "admins name anything");

        // The per-user exemption.
        assert!(set(Some(&react), Some(&["Not A User".to_owned()])).is_err(), "names are checked as usernames");
        set(Some(&react), Some(&["emmaarcheyea".to_owned()])).unwrap();
        let emma = policy("emmaarcheyea", false);
        assert!(!emma.limits(), "a listed user is not limited");
        assert!(known().iter().all(|s| emma.allows(s) && refusal(&emma, s).is_none()), "a listed user starts every starter");
        assert!(!emma.admin, "and is no admin");
        assert!(!(emma.admin && emma.server), "so ide.rs can_set_starters stays false");
        assert_eq!(emma.unrestricted_users, None, "and does not see who else is listed");
        let other = policy("someone", false);
        assert!(other.limits() && !other.unrestricted, "an unlisted user is still limited");
        assert!(refusal(&other, starters::SHINY_CHAOS).is_some());
        assert_eq!(other.allowed.as_deref(), Some(&["node-blank-react".to_owned(), starters::NODE_SITE.to_owned()][..]));
        let admin = policy("drennanfreddy", true);
        assert!(admin.admin && !admin.limits() && !admin.unrestricted, "admins unchanged");
        assert_eq!(admin.unrestricted_users.as_deref(), Some(&["emmaarcheyea".to_owned()][..]), "admins see the list to edit it");
        let admin_listed = policy("emmaarcheyea", true);
        assert!(!admin_listed.unrestricted, "an admin's answer does not depend on the list");

        // An admin saving the allowed list from an older client keeps the exemption.
        set(Some(&[starters::NODE_SITE.to_owned()]), None).unwrap();
        assert_eq!(unrestricted(), vec!["emmaarcheyea".to_owned()], "set() keeps the unrestricted list");
        assert_eq!(allowed(), Some(vec![starters::NODE_SITE.to_owned()]));
        // Lifting the limit keeps it too, and the file stays.
        set(None, None).unwrap();
        assert_eq!(allowed(), None);
        assert_eq!(unrestricted(), vec!["emmaarcheyea".to_owned()]);
        // A hand-edited file: `allowed` kept, names that are not usernames ignored.
        std::fs::write(&path, r#"{"allowed":["node-site"],"unrestricted":["emmaarcheyea","../root"]}"#).unwrap();
        assert_eq!(unrestricted(), vec!["emmaarcheyea".to_owned()]);
        assert!(!policy("emmaarcheyea", false).limits());
        // Emptying both removes the file: no limit, as before.
        set(None, Some(&[])).unwrap();
        assert!(!path.exists());
        assert_eq!(allowed(), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn older_clients_and_answers_still_parse() {
        let q: crate::api::Query = serde_json::from_str(r#"{"q":"set_starter_policy","allowed":["node-site"]}"#).unwrap();
        assert!(matches!(q, crate::api::Query::SetStarterPolicy { unrestricted: None, .. }));
        let p: StarterPolicy = serde_json::from_str(r#"{"allowed":["node-site"],"admin":false,"server":true}"#).unwrap();
        assert!(p.limits() && !p.unrestricted);
    }
}

//! rtk per project (operator, 2026-12-02: "all agents in all domains must use
//! rtk built from source and distributed through module load, allow user to
//! turn on/off per cove project if admin"). Every agent's Bash call goes
//! through rtk (scripts/rtk/README.md: managed settings and
//! /usr/local/bin/ndexr-rtk-hook); this keeps the list of projects an admin
//! turned it off for, which the hook reads.
//!
//! Root's file, /etc/cove/rtk/projects.json `{"off": ["<host>", ...]}`, never
//! a file in the project: its owner could edit that. Its own folder, because
//! cells bind-mount the folder (a mounted file would keep the inode a rename
//! replaces). No file: on everywhere.

use std::path::PathBuf;

fn file() -> PathBuf {
    std::env::var_os("COVE_RTK_FILE").map_or_else(|| PathBuf::from("/etc/cove/rtk/projects.json"), PathBuf::from)
}

/// The projects rtk is off for.
pub fn off() -> Vec<String> {
    std::fs::read_to_string(file())
        .ok()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| Some(v.get("off")?.as_array()?.iter().filter_map(|s| s.as_str().map(str::to_owned)).collect()))
        .unwrap_or_default()
}

pub fn state(host: &str, can_set: bool) -> crate::api::RtkProject {
    let host = host.trim().to_ascii_lowercase();
    crate::api::RtkProject { on: !off().iter().any(|h| *h == host), host, can_set }
}

/// Turn rtk on or off for `host`; the caller has checked the asker is an admin.
pub fn set(host: &str, on: bool) -> Result<crate::api::RtkProject, String> {
    let host = host.trim().to_ascii_lowercase();
    if !crate::host::is_host_name(&host) || !host.contains('.') {
        return Err(format!("{host}: not a domain name"));
    }
    let mut list = off();
    list.retain(|h| *h != host);
    if !on {
        list.push(host.clone());
    }
    list.sort();
    list.dedup();
    let path = file();
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    }
    let text = serde_json::to_string_pretty(&serde_json::json!({ "off": list })).map_err(|e| e.to_string())? + "\n";
    let tmp = path.with_extension("json.new");
    std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, &path)).map_err(|e| format!("cannot write {}: {e}", path.display()))?;
    Ok(state(&host, true))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_list_round_trip() {
        let dir = std::env::temp_dir().join(format!("cove-rtk-{}", std::process::id()));
        std::env::set_var("COVE_RTK_FILE", dir.join("projects.json"));
        assert!(state("a.ndexr.io", false).on, "no file: on");
        assert!(set("Not A Host", false).is_err());
        let s = set("A.ndexr.io", false).unwrap();
        assert!(!s.on && s.host == "a.ndexr.io");
        assert!(state("b.ndexr.io", false).on, "others stay on");
        set("a.ndexr.io", false).unwrap();
        assert_eq!(off(), vec!["a.ndexr.io".to_owned()], "no duplicates");
        assert!(set("a.ndexr.io", true).unwrap().on);
        assert!(off().is_empty());
        // The hook greps the file for "<host>" in quotes: keep that shape.
        set("c.x.ndexr.io", false).unwrap();
        assert!(std::fs::read_to_string(dir.join("projects.json")).unwrap().contains("\"c.x.ndexr.io\""));
        let _ = std::fs::remove_dir_all(&dir);
    }
}

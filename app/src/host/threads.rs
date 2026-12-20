//! An agent's threads: the current one, and the ones put away.
//!
//! A thread is a folder of runs (`<id>.prompt`, `.stream`, `.done`). Starting
//! a new thread moves nothing: the newest run's id is written to
//! `threads.json` as a cut, and the runs are read as parts between cuts - the
//! last part is the current thread, the one the pane shows and the next turn
//! resumes. A folder with no `threads.json` is one thread, as every folder
//! was before this, so nothing older breaks. The newest cut is also written
//! as plain text to `.cut`, for the platform's R script (host.rs AGENT_R),
//! which resumes the newest session of the thread.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::api::{AgentTurn, ThreadInfo, ThreadsView};

const FILE: &str = "threads.json";
const CUT: &str = ".cut";

#[derive(Default, Serialize, Deserialize)]
struct Kept {
    cuts: Vec<String>,
}

pub fn cuts(td: &Path) -> Vec<String> {
    std::fs::read(td.join(FILE)).ok().and_then(|b| serde_json::from_slice::<Kept>(&b).ok()).map(|k| k.cuts).unwrap_or_default()
}

/// `ids` (oldest first) cut after each cut id still among them: the threads
/// put away, then the current one (empty before its first turn). A cut whose
/// run is gone is ignored.
pub fn parts(ids: &[String], cuts: &[String]) -> Vec<Vec<String>> {
    let mut at: Vec<usize> = cuts.iter().filter_map(|c| ids.iter().position(|i| i == c)).collect();
    at.sort_unstable();
    at.dedup();
    let (mut out, mut from) = (Vec::new(), 0);
    for p in at {
        out.push(ids[from..=p].to_vec());
        from = p + 1;
    }
    out.push(ids[from..].to_vec());
    out
}

/// The runs of the current thread, from `ids` oldest first.
pub fn current(td: &Path, ids: Vec<String>) -> Vec<String> {
    parts(&ids, &cuts(td)).pop().unwrap_or_default()
}

/// Put the current thread away: the next turn starts a new one. Nothing to
/// put away (no turn since the last cut) is not an error and cuts nothing.
pub fn cut_now(td: &Path, ids: &[String]) -> Result<(), String> {
    let mut c = cuts(td);
    let Some(last) = ids.last() else { return Ok(()) };
    if parts(ids, &c).pop().is_none_or(|p| p.is_empty()) {
        return Ok(());
    }
    c.push(last.clone());
    let json = serde_json::to_vec_pretty(&Kept { cuts: c }).map_err(|e| e.to_string())?;
    std::fs::write(td.join(FILE), json).map_err(|e| format!("{}: {e}", td.join(FILE).display()))?;
    std::fs::write(td.join(CUT), format!("{last}\n")).map_err(|e| format!("{}: {e}", td.join(CUT).display()))
}

/// A thread's first words: its first prompt's first line, cut short.
fn title(td: &Path, id: &str) -> String {
    let t = std::fs::read_to_string(td.join(format!("{id}.prompt"))).unwrap_or_default();
    let one = t.split_whitespace().take(14).collect::<Vec<_>>().join(" ");
    if one.chars().count() > 80 { format!("{}…", one.chars().take(79).collect::<String>()) } else { one }
}

fn at(td: &Path, id: &str) -> i64 {
    std::fs::metadata(td.join(format!("{id}.prompt"))).and_then(|m| m.modified()).ok().and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs() as i64)
}

/// Answer `Query::AgentThreads` for the thread folder `td` whose runs, oldest
/// first, are `ids`; `turn` reads one run as a turn.
pub fn view(td: &Path, ids: Vec<String>, op: &str, id: &str, turn: &dyn Fn(&str) -> AgentTurn) -> Result<ThreadsView, String> {
    match op {
        "list" | "open" => {}
        "new" => cut_now(td, &ids)?,
        o => return Err(format!("{o}: not a thread operation")),
    }
    let parts = parts(&ids, &cuts(td));
    let last = parts.len() - 1;
    let mut threads: Vec<ThreadInfo> = parts
        .iter()
        .enumerate()
        .filter(|(_, p)| !p.is_empty())
        .map(|(i, p)| ThreadInfo { id: p.last().cloned().unwrap_or_default(), title: title(td, &p[0]), at: at(td, &p[0]), turns: p.len(), current: i == last })
        .collect();
    threads.reverse();
    let turns = if op == "open" {
        let part = parts.iter().find(|p| p.last().is_some_and(|l| l == id)).ok_or_else(|| format!("no thread {id}"))?;
        part[part.len().saturating_sub(40)..].iter().map(|i| turn(i)).collect()
    } else {
        Vec::new()
    };
    Ok(ThreadsView { threads, turns })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(n: usize) -> Vec<String> {
        (1..=n).map(|i| format!("r{i}")).collect()
    }

    #[test]
    fn runs_are_read_in_parts_between_cuts() {
        let cut = |c: &[&str]| c.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(parts(&ids(3), &[]), vec![ids(3)]);
        assert_eq!(parts(&ids(4), &cut(&["r2"])), vec![cut(&["r1", "r2"]), cut(&["r3", "r4"])]);
        assert_eq!(parts(&ids(2), &cut(&["r2"])), vec![cut(&["r1", "r2"]), vec![]], "the new thread has no turn yet");
        assert_eq!(parts(&ids(3), &cut(&["gone", "r1"])), vec![cut(&["r1"]), cut(&["r2", "r3"])], "a cut whose run is gone is ignored");
    }

    #[test]
    fn a_new_thread_keeps_the_old_one_and_starts_empty() {
        let td = std::env::temp_dir().join(format!("cove-threads-{}", std::process::id()));
        std::fs::create_dir_all(&td).unwrap();
        for i in ids(3) {
            std::fs::write(td.join(format!("{i}.prompt")), format!("ask {i}\nmore")).unwrap();
        }
        let turn = |i: &str| AgentTurn { id: i.into(), ..Default::default() };
        // an old folder is one thread
        let v = view(&td, ids(3), "list", "", &turn).unwrap();
        assert_eq!((v.threads.len(), v.threads[0].turns, v.threads[0].current, v.threads[0].title.as_str()), (1, 3, true, "ask r1 more"));
        // new: the three turns are put away and the current thread is empty
        let v = view(&td, ids(3), "new", "", &turn).unwrap();
        assert_eq!(v.threads.len(), 1);
        assert!(!v.threads[0].current && v.threads[0].id == "r3");
        assert!(current(&td, ids(3)).is_empty());
        assert_eq!(std::fs::read_to_string(td.join(".cut")).unwrap(), "r3\n");
        // new again with no turn since cuts nothing
        view(&td, ids(3), "new", "", &turn).unwrap();
        assert_eq!(cuts(&td), vec!["r3".to_string()]);
        // a turn after it is the current thread; the past one opens
        std::fs::write(td.join("r4.prompt"), "fresh start").unwrap();
        let v = view(&td, ids(4), "open", "r3", &turn).unwrap();
        assert_eq!(v.turns.len(), 3);
        assert_eq!(v.threads.iter().map(|t| (t.current, t.turns)).collect::<Vec<_>>(), vec![(true, 1), (false, 3)]);
        assert_eq!(current(&td, ids(4)), vec!["r4".to_string()]);
        assert!(view(&td, ids(4), "open", "nope", &turn).is_err());
        std::fs::remove_dir_all(&td).unwrap();
    }
}

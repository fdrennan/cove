//! Holding a prose agent to prose (referral #1173, from prozen.ndexr.io).
//!
//! The `house-voice` agent (.claude/agents/house-voice.md in the ndexr repo)
//! promises to change words only: string literals in a module.r, the prose
//! of a document. Nothing checked that. When a run ends, `after_run` reads
//! its stream for the edits house-voice made (Claude Code tags a subagent's
//! messages with the call that started it, project/prose.rs
//! `subagent_edits`), rebuilds each file as it was before them, and holds
//! the pair to the prose guard: a document's rules, or for R source, its
//! code tokens outside string literals unchanged.
//!
//! A file that broke a rule is put back as it was before house-voice's edits
//! when this process owns it (the operator's session, or a person's own on
//! their own files); answered by `cove multiuser` as root it is only flagged,
//! since root never writes where a person's run pointed it. The verdict is
//! kept beside the run as `<id>.prose`, so a second poll neither checks nor
//! puts back again.

use std::path::Path;

use crate::project::prose::{self, AgentEdit};

/// The prose agent this check holds to prose.
const AGENT: &str = "house-voice";

/// The verdict on run `id` once it has ended: None when house-voice made no
/// edit in it; else (any rule broken, the words to show in the thread).
pub fn after_run(runs: &Path, id: &str) -> Option<(bool, String)> {
    let kept = runs.join(format!("{id}.prose"));
    if let Ok(t) = std::fs::read_to_string(&kept) {
        let t = t.trim();
        return (!t.is_empty()).then(|| (!t.contains("and no code."), t.to_owned()));
    }
    let stream = std::fs::read_to_string(runs.join(format!("{id}.stream"))).ok()?;
    // Every run's init line lists the agents; only a run that started one
    // names it as a subagent_type.
    let edits = if stream.contains(&format!("\"subagent_type\":\"{AGENT}\"")) { prose::subagent_edits(&stream, AGENT) } else { Vec::new() };
    let verdict = verdict(&edits);
    let _ = std::fs::write(&kept, verdict.as_ref().map_or("", |(_, t)| t.as_str()));
    verdict
}

fn verdict(edits: &[AgentEdit]) -> Option<(bool, String)> {
    if edits.is_empty() {
        return None;
    }
    let mut files: Vec<(&str, Vec<AgentEdit>)> = Vec::new();
    for e in edits {
        match files.iter_mut().find(|(p, _)| *p == e.path) {
            Some((_, v)) => v.push(e.clone()),
            None => files.push((&e.path, vec![e.clone()])),
        }
    }
    let (mut clean, mut said, mut broke) = (0usize, Vec::new(), false);
    for (path, edits) in &files {
        match one_file(path, edits) {
            Ok(None) => clean += 1,
            Ok(Some(line)) => {
                broke = true;
                said.push(line);
            }
            Err(line) => said.push(line),
        }
    }
    let head = if broke {
        format!("Prose guard: house-voice changed code, not only words ({} of {} file(s) clean).", clean, files.len())
    } else if said.is_empty() {
        format!("Prose guard: house-voice changed the words of {} file(s) and no code.", files.len())
    } else {
        format!("Prose guard: house-voice changed {} file(s); {} could not be checked.", files.len(), said.len())
    };
    Some((broke || !said.is_empty(), std::iter::once(head).chain(said).collect::<Vec<_>>().join("\n")))
}

/// Ok(None): words only. Ok(Some): a rule broken (and what was done).
/// Err: not checkable, with why.
fn one_file(path: &str, edits: &[AgentEdit]) -> Result<Option<String>, String> {
    let now = std::fs::read_to_string(path).map_err(|e| format!("{path}: not checked ({e})"))?;
    let before = match prose::undo_edits(&now, edits) {
        Ok(b) => b,
        // Put back already (an earlier check), or changed since by someone else.
        Err(_) if prose::redo_edits(&now, edits).is_some() => return Ok(None),
        Err(e) => return Err(format!("{path}: not checked - {e}")),
    };
    let broken = prose::check_file(path, &before, &now).map_err(|e| format!("{path}: {e}"))?;
    if broken.is_empty() {
        return Ok(None);
    }
    let why = broken.iter().map(|b| format!("line {} · {}: {}", b.line, prose::what(b.rule), b.detail)).collect::<Vec<_>>().join("; ");
    let mine = {
        use std::os::unix::fs::MetadataExt;
        let me = unsafe { libc::geteuid() };
        me != 0 && std::fs::metadata(path).is_ok_and(|m| m.uid() == me)
    };
    let done = if !mine {
        "flagged, not put back (this server does not own it): review it".to_owned()
    } else {
        match std::fs::OpenOptions::new().write(true).truncate(true).open(path).and_then(|mut f| std::io::Write::write_all(&mut f, before.as_bytes())) {
            Ok(()) => "put back as it was before house-voice".to_owned(),
            Err(e) => format!("could not put it back ({e}): review it"),
        }
    };
    Ok(Some(format!("{path}: {done} - {why}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn edit(path: &str, old: &str, new: &str) -> AgentEdit {
        AgentEdit { path: path.into(), old: old.into(), new: new.into(), all: false, tool: "Edit".into() }
    }

    /// A throwaway folder, never a real project: one R file reworded, one
    /// whose code house-voice changed. The second is put back.
    #[test]
    fn a_house_voice_code_change_is_put_back() {
        let dir = std::env::temp_dir().join(format!("cove-prosecheck-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (ok, bad) = (dir.join("ok.r"), dir.join("bad.r"));
        let src = "ui <- function(id) tags$p(\"We utilise it.\")\n";
        std::fs::write(&ok, src.replace("utilise", "use")).unwrap();
        std::fs::write(&bad, src.replace("tags$p(\"We utilise it.\")", "tags$div(\"We use it.\")")).unwrap();
        let (ok_s, bad_s) = (ok.display().to_string(), bad.display().to_string());
        let edits = vec![edit(&ok_s, "utilise", "use"), edit(&bad_s, "tags$p(\"We utilise it.\")", "tags$div(\"We use it.\")")];
        let (broke, text) = verdict(&edits).unwrap();
        assert!(broke, "{text}");
        assert!(text.contains("1 of 2 file(s) clean") && text.contains("bad.r: put back"), "{text}");
        assert_eq!(std::fs::read_to_string(&bad).unwrap(), src);
        assert_eq!(std::fs::read_to_string(&ok).unwrap(), src.replace("utilise", "use"));
        // Checked again: the put-back file reads as done, not as a new breach.
        let (broke, text) = verdict(&edits).unwrap();
        assert!(!broke, "{text}");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

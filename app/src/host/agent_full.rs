//! A thread grown too long for Claude to answer, said in plain words.
//!
//! Each turn resumes the thread's whole conversation, pictures included, and
//! sends it again. On 2026-12-23 marcescence.com's thread had reached 82 MB
//! with 104 screenshots; from then on every turn waited 15 minutes and ended
//! in Claude Code's own "API Error: No response from API (waited 5m, then 10m
//! on the retry) ...", which read as ndexr's API being down. A fresh run in
//! the same folder answered in 17 s. So a turn that fails that way says what
//! happened and what to do (`thread_full`, beside the error), with the
//! thread's measured size where its transcript is readable here.
use std::path::{Path, PathBuf};

/// The event kind the agent panel shows as guidance with New thread.
pub(crate) const KIND: &str = "thread_full";

/// What the person reads under the error.
pub(crate) const ADVICE: &str = "This thread has grown too long for Claude to answer: every message sends the whole conversation again, screenshots included, and Claude stopped replying to it. Start a New thread - your project's files and its CLAUDE.md, CONTEXT.md and other notes stay, and the agent reads them again. Sending fewer full-screen screenshots keeps a thread going longer.";

/// Whether a failed turn's text is Claude saying the conversation is too
/// big to answer, rather than a sign-in, a quota or a network outage.
pub(crate) fn too_full(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    [
        "no response from api",
        "prompt is too long",
        "request too large",
        "request_too_large",
        "input is too long",
        "context window",
        "exceeds the maximum",
        "413",
    ]
    .iter()
    .any(|p| t.contains(p))
}

/// Claude Code's folder for a working directory: every character that is
/// not a letter or digit becomes '-'.
fn project_dir(home: &Path, cwd: &str) -> PathBuf {
    let name: String = cwd.chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).collect();
    home.join(".claude/projects").join(name)
}

/// The run's session and folder, from the init line at the head of its stream.
fn session_of(stream: &Path) -> Option<(String, String)> {
    use std::io::{BufRead, BufReader};
    let f = std::fs::File::open(stream).ok()?;
    for line in BufReader::new(f).lines().take(40) {
        let line = line.ok()?;
        let Ok(v) = serde_json::from_str::<serde_json::Value>(&line) else { continue };
        if v["type"] == "system" && v["subtype"] == "init" {
            return Some((v["session_id"].as_str()?.to_owned(), v["cwd"].as_str()?.to_owned()));
        }
    }
    None
}

/// "82 MB, 104 screenshots": the size of the conversation a run resumed.
pub(crate) fn weight(runs: &Path, id: &str, home: &Path) -> Option<String> {
    let (session, cwd) = session_of(&runs.join(format!("{id}.stream")))?;
    if session.is_empty() || !session.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    let file = project_dir(home, &cwd).join(format!("{session}.jsonl"));
    let bytes = std::fs::read(&file).ok()?;
    const PICTURE: &[u8] = b"\"type\":\"image\"";
    let pictures = bytes.windows(PICTURE.len()).filter(|w| *w == PICTURE).count();
    let mb = bytes.len() as f64 / 1e6;
    Some(match pictures {
        0 => format!("{mb:.0} MB"),
        1 => format!("{mb:.0} MB, 1 screenshot"),
        n => format!("{mb:.0} MB, {n} screenshots"),
    })
}

/// The advice, with the thread's size where it is known.
pub(crate) fn advice(size: Option<&str>) -> String {
    match size {
        Some(s) => format!("{ADVICE} (This thread: {s}.)"),
        None => ADVICE.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn claude_saying_the_thread_is_too_big_is_told_apart() {
        assert!(too_full("API Error: No response from API (waited 5m, then 10m on the retry). If a proxy ..."));
        assert!(too_full("Prompt is too long"));
        assert!(too_full("API Error: 413 request_too_large"));
        assert!(!too_full("Failed to authenticate. API Error: 401 OAuth access token is invalid."));
        assert!(!too_full("Claude usage limit reached"));
    }

    #[test]
    fn a_thread_is_measured_from_its_run() {
        let t = std::env::temp_dir().join(format!("cove-full-{}", std::process::id()));
        let runs = t.join("runs");
        std::fs::create_dir_all(&runs).unwrap();
        std::fs::write(
            runs.join("r1.stream"),
            "{\"type\":\"system\",\"subtype\":\"init\",\"cwd\":\"/home/u/my.site\",\"session_id\":\"ab-12\"}\n",
        )
        .unwrap();
        let dir = t.join("home/.claude/projects/-home-u-my-site");
        std::fs::create_dir_all(&dir).unwrap();
        let line = "{\"type\":\"image\",\"data\":\"x\"}".repeat(3);
        std::fs::write(dir.join("ab-12.jsonl"), format!("{line}{}", " ".repeat(2_000_000))).unwrap();
        assert_eq!(weight(&runs, "r1", &t.join("home")).as_deref(), Some("2 MB, 3 screenshots"));
        assert_eq!(weight(&runs, "nope", &t.join("home")), None);
        assert!(advice(Some("2 MB")).ends_with("(This thread: 2 MB.)"));
        std::fs::remove_dir_all(&t).unwrap();
    }
}

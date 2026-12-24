//! A thread grown too long for Claude to answer, said in plain words.
//!
//! Each turn resumes the thread's whole conversation, pictures included, and
//! sends it again. On 2026-12-23 marcescence.com's turns waited 15 minutes and
//! ended in Claude Code's own "API Error: No response from API ...", which
//! read as ndexr's API being down. Most of it was the server's upload limit
//! (scripts/ndexr-uplink-shape.sh), which AI services now have their own share
//! of. Since 2026-12-24 the runner (ndexr-claude-run) recovers by itself: a
//! thread is summarised at 250k tokens, and a turn that gets no answer is sent
//! once more in a new conversation that is told what was said and done. A turn
//! on the person's own computer does the same (localagent.rs). So the first
//! such error says that; only the second asks the person for anything.
use crate::api::AgentChunk;
use std::path::Path;

/// The event kind the agent panel shows as guidance with New thread.
pub(crate) const KIND: &str = "thread_full";
/// The kind for a message being sent again: words only, nothing to press.
pub(crate) const TRYING: &str = "trying_again";

/// What the person reads under the error while the message goes again.
pub(crate) const RETRYING: &str = "Claude did not answer this conversation, so your message is being sent again by itself, in a new one that knows what was said here. There is nothing to do.";

/// What the person reads when there is no other try to come.
pub(crate) const ADVICE: &str = "Claude is not answering, and a new conversation did not help. The connection to Claude is the likely cause. Your files and notes are as the agent left them: send the message again in a few minutes, or start a New thread.";

/// The size, in tokens, at which Claude Code summarises a conversation and
/// carries on, and how long it waits for the start of a reply before asking
/// again. The same as ndexr-claude-run's; a person's own setting wins.
pub(crate) const LIMITS: [(&str, &str); 2] = [("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "250000"), ("CLAUDE_STREAM_FIRST_BYTE_TIMEOUT_MS", "150000")];

/// What Claude Code says when a conversation is not answered.
const SAYS: [&str; 5] = ["no response from api", "prompt is too long", "request too large", "request_too_large", "input is too long"];

/// Whether a failed turn's text is a conversation that got no answer, rather
/// than a sign-in, a quota or a network outage.
pub(crate) fn too_full(text: &str) -> bool {
    let t = text.to_ascii_lowercase();
    SAYS.iter().any(|p| t.contains(p))
}

/// The shell test for the same, on the stream a turn just wrote.
pub(crate) fn unanswered_test(stream: &str) -> String {
    format!("grep '\"type\":\"result\"' {stream} | tail -n 1 | grep '\"is_error\":true' | grep -qiE '{}'", SAYS.join("|"))
}

/// Says of each unanswered try in `chunk` (read from `offset`) whether the
/// message went again: the first did, unless the run ended with it.
pub(crate) fn settle(stream: &Path, offset: u64, chunk: &mut AgentChunk) {
    if !chunk.events.iter().any(|e| e.kind == KIND) {
        return;
    }
    let all = std::fs::read(stream).unwrap_or_default();
    let results = |b: &[u8]| String::from_utf8_lossy(b).lines().filter(|l| l.contains("\"type\":\"result\"")).count();
    let before = results(&all[..all.len().min(offset as usize)]);
    let again = !chunk.done || results(&all) > 1;
    let first = chunk.events.iter_mut().find(|e| e.kind == KIND);
    if let Some(e) = first.filter(|_| before == 0 && again) {
        (e.kind, e.text) = (TRYING.into(), RETRYING.into());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NO: &str = "{\"type\":\"result\",\"is_error\":true,\"result\":\"API Error: No response from API (waited 2m)\"}\n";
    const YES: &str = "{\"type\":\"result\",\"is_error\":false,\"result\":\"No response from API was the error; fixed\"}\n";

    #[test]
    fn a_conversation_with_no_answer_is_told_apart() {
        assert!(too_full("API Error: No response from API (waited 5m, then 10m on the retry). If a proxy ..."));
        assert!(too_full("Prompt is too long"));
        assert!(too_full("API Error: 413 request_too_large"));
        assert!(!too_full("Failed to authenticate. API Error: 401 OAuth access token is invalid."));
        assert!(!too_full("Claude usage limit reached"));
    }

    #[test]
    fn the_first_miss_is_sent_again_and_the_second_asks_the_person() {
        let f = std::env::temp_dir().join(format!("cove-full-{}", std::process::id()));
        let kinds = |text: &str, offset: usize, done: bool| {
            std::fs::write(&f, text).unwrap();
            let mut c = AgentChunk { done, ..Default::default() };
            text[offset..].lines().for_each(|l| crate::host::agent_events(l, &mut c));
            settle(&f, offset as u64, &mut c);
            c.events.into_iter().map(|e| e.kind).filter(|k| k != "error").collect::<Vec<_>>()
        };
        assert_eq!(kinds(NO, 0, false), [TRYING]);
        assert_eq!(kinds(NO, 0, true), [KIND]);
        assert_eq!(kinds(&format!("{NO}{YES}"), 0, true), [TRYING]);
        assert_eq!(kinds(&format!("{NO}{NO}"), 0, true), [TRYING, KIND]);
        assert_eq!(kinds(&format!("{NO}{NO}"), NO.len(), true), [KIND]);
        std::fs::remove_file(&f).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn the_shell_reads_a_stream_the_same_way() {
        let f = std::env::temp_dir().join(format!("cove-full-sh-{}", std::process::id()));
        let missed = |text: &str| {
            std::fs::write(&f, text).unwrap();
            std::process::Command::new("sh").args(["-c", &unanswered_test(&f.display().to_string())]).status().unwrap().success()
        };
        assert!(missed(NO));
        assert!(!missed(YES));
        assert!(!missed(&format!("{NO}{YES}")));
        assert!(!missed(""));
        std::fs::remove_file(&f).unwrap();
    }
}

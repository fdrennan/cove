//! How a turn may act: the modes in the agent's selector, and what each model
//! is told about the one picked. One table, read by the selector (ui/agent.rs)
//! and by every runner (host/localagent: Claude Code, Codex, OpenCode), so the
//! model calls the mode what the person sees.
//!
//! Why the brief exists (operator, 2026-12-09: "ask is called plan mode"):
//! Ask and Plan are enforced by the agent's own permissions, and Claude Code
//! names its read-only permission "plan mode". With nothing else to go on, an
//! Ask turn told the person "Plan mode is on ... say the word and I'll
//! restart it", naming a mode they had not picked and a way out that does
//! not exist. The platform's wrapper (src/host-bin/ndexr-claude-run, `case
//! "$RUN_MODE"`) carries the same words for platform threads; keep them in step.

/// (mode, label, what it means): exec.ndexr.io's modes (operator, 2026-10-16:
/// "exec and agents need auto, plan, etc modes").
pub const MODES: [(&str, &str, &str); 5] = [
    ("build", "Auto", "does the work: edits files and runs commands"),
    // Auto for a live talk (operator, 2026-11-09: "presentation mode ... should
    // go under the auto ... we want Sonnet to be able to quickly modify files"):
    // runs as Auto on Sonnet, keeps changes small and replies in one line; and
    // Listen, acting for this box, tells it each piece is from a live talk.
    ("present", "Presenting", "Auto for a live talk: Sonnet, small fast changes, one-line replies - Listen keeps the page in step with the talk"),
    // Setup's Supervised (operator, 2026-11-27): edits files in the project,
    // runs no commands - enforced by the agent's own permissions (Claude Code
    // acceptEdits, Codex workspace-write), never only asked for in words.
    ("supervised", "Supervised", "edits files in the project - runs no commands"),
    ("plan", "Plan", "thinks it through and writes a plan - changes nothing"),
    ("ask", "Ask", "answers questions - reads, never changes"),
];

/// What the model is told about `mode` (None or an unknown mode is Auto).
pub fn brief(mode: Option<&str>) -> String {
    let (id, label, _) = MODES.iter().copied().find(|(m, _, _)| Some(*m) == mode).unwrap_or(MODES[0]);
    let what = match id {
        "present" => "Auto during a live talk: make the one small change asked for, fast, and reply in one line.",
        "supervised" => "Edit files in the project yourself with your edit and write tools. You run no commands: if one must run, name it in one line at the end and say why.",
        "plan" => "Change nothing. Read what you need, then give a plan: the files to change, what changes in each, and the risks.",
        "ask" => "Change nothing. Answer the question from what you read. If the answer means changing files, say which and what.",
        _ => "Do the work yourself, end to end: edit files and run commands. Where the request is ambiguous, take the most reasonable reading, say so, and keep going.",
    };
    let names = MODES.iter().map(|(_, l, _)| *l).collect::<Vec<_>>().join(", ");
    let rest = match id {
        "supervised" => " Your tools enforce this by allowing edits and refusing commands: a refused command is Supervised working, not an error. Call it Supervised mode, as the person does; to have commands run, the person picks Auto in the selector beside the message box.".to_owned(),
        "plan" | "ask" => format!(
            " Your tools may enforce this with a permission mode of their own under another name (Claude Code calls its read-only one \"plan mode\"): that is how {label} is enforced, not a different mode. Call it {label} mode, as the person does. To have you go further, the person picks another mode in the selector beside the message box (Auto does the work); never tell them to \"say the word\"."
        ),
        _ => String::new(),
    };
    format!("Mode: {label}. The person picked {label} in Cove's mode selector ({names}). {what}{rest}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_mode_is_named_as_the_selector_names_it() {
        for (id, label, _) in MODES {
            let b = brief(Some(id));
            assert!(b.starts_with(&format!("Mode: {label}.")), "{b}");
        }
        let ask = brief(Some("ask"));
        assert!(ask.contains("Call it Ask mode") && ask.contains("\"plan mode\""), "{ask}");
        assert!(brief(None).starts_with("Mode: Auto."));
        assert!(brief(Some("nonsense")).starts_with("Mode: Auto."));
    }
}

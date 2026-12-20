//! Coding agents Cove runs over the Agent Client Protocol (ACP, JSON-RPC on
//! the agent's stdin and stdout; agentclientprotocol.com). One table, so the
//! picker, the runner and the install all name an agent the same way, and a
//! new one is one row (operator, 2026-12-20: "alternatives to claude code
//! and how to set them up - has to be integrated well into cove threads").
//!
//! The thread stays Cove's: each turn is a file in the thread whichever agent
//! ran it, and a thread that moves to another agent hands it what was said
//! since it last spoke (host/localagent.rs handoff).
//!
//! Launch lines measured 2026-12-20 with each package's own --help and an ACP
//! `initialize` (Gemini 0.74.1, Qwen Code 0.30.8, Copilot 1.0.129, Cline
//! 3.0.77, codex-acp 2.16.1, claude-agent-acp 0.118.1, OpenCode 2.4.4).

/// One agent: its picker id (`acp:<id>`), its name, how it is started, and
/// where it comes from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Agent {
    pub id: &'static str,
    pub name: &'static str,
    /// Its program and arguments; the program is looked for on PATH, then in
    /// Cove's own install folder (host/localagent/acp.rs).
    pub argv: &'static [&'static str],
    /// The npm package that installs it with the stack's Node.js; "" when it
    /// comes another way (a stack module, its own installer).
    pub npm: &'static str,
    /// A stack module that carries it, loaded before it starts; "" for none.
    pub module: &'static str,
    /// How a person signs it in, said when it answers "authentication
    /// required". Its own words come first when it gives them.
    pub sign_in: &'static str,
}

pub const AGENTS: &[Agent] = &[
    Agent {
        id: "codex",
        name: "Codex",
        argv: &["codex-acp"],
        npm: "@agentclientprotocol/codex-acp",
        module: "",
        sign_in: "add your OpenAI key in Credentials (the key at the top right), or run `codex login` in the Terminal",
    },
    Agent {
        id: "gemini",
        name: "Gemini CLI",
        argv: &["gemini", "--acp"],
        npm: "@google/gemini-cli",
        module: "",
        sign_in: "run `gemini` once in the Terminal and log in with Google, or set GEMINI_API_KEY",
    },
    Agent {
        id: "opencode",
        name: "OpenCode",
        argv: &["opencode", "acp"],
        npm: "",
        module: "OpenCode",
        sign_in: "run `opencode auth login` in the Terminal to add a provider",
    },
    Agent {
        id: "qwen",
        name: "Qwen Code",
        argv: &["qwen", "--acp"],
        npm: "@qwen-code/qwen-code",
        module: "",
        sign_in: "run `qwen` once in the Terminal and pick a sign-in, or set OPENAI_API_KEY",
    },
    Agent {
        id: "copilot",
        name: "GitHub Copilot",
        argv: &["copilot", "--acp"],
        npm: "@github/copilot",
        module: "",
        sign_in: "run `copilot login` in the Terminal",
    },
    Agent {
        id: "cline",
        name: "Cline",
        argv: &["cline", "--acp"],
        npm: "cline",
        module: "",
        sign_in: "run `cline auth` in the Terminal",
    },
    Agent {
        id: "goose",
        name: "Goose",
        argv: &["goose", "acp"],
        npm: "",
        module: "",
        sign_in: "install Goose (block.github.io/goose) and run `goose configure` in the Terminal",
    },
    Agent {
        id: "claude",
        name: "Claude Code (ACP)",
        argv: &["claude-agent-acp"],
        npm: "@agentclientprotocol/claude-agent-acp",
        module: "",
        sign_in: "connect Claude in Credentials, or run `claude` once in the Terminal and log in",
    },
];

/// How the thread handoff Cove puts in front of a request begins and ends
/// (host/localagent.rs handoff); the thread's bubble shows only what follows
/// (ui/agent.rs shown_prompt).
pub const HANDOFF_HEAD: &str = "[Thread handoff - from Cove, not typed by the person]";
pub const HANDOFF_END: &str = "\n[End of handoff] The request now:\n";

/// The agent a picker id names: `acp:gemini`, or `acp:opencode/<model>`
/// with the model the agent itself offers.
pub fn parse(model: &str) -> Option<(&'static Agent, Option<&str>)> {
    let rest = model.strip_prefix("acp:")?;
    let (id, m) = match rest.split_once('/') {
        Some((id, m)) if !m.trim().is_empty() => (id, Some(m.trim())),
        _ => (rest, None),
    };
    AGENTS.iter().find(|a| a.id == id).map(|a| (a, m))
}

/// What the picker and the thread call a turn's agent: "Gemini CLI",
/// "Codex"; None for a model that is not an ACP agent.
pub fn name_of(model: &str) -> Option<&'static str> {
    parse(model).map(|(a, _)| a.name)
}

/// The permission a turn gives what the agent asks to do, by Cove's mode:
/// Plan and Ask change nothing; Supervised edits and runs no command; Auto
/// and Presenting do the work, as Claude's bypassPermissions does.
pub fn allows(mode: Option<&str>, tool_kind: &str) -> bool {
    match mode {
        Some("plan" | "ask") => matches!(tool_kind, "read" | "search" | "think" | "fetch"),
        Some("supervised") => tool_kind != "execute",
        _ => true,
    }
}

/// The agent's own session mode a Cove mode asks for, in order of
/// preference: the first the agent offers is set (OpenCode: build/plan;
/// Claude: default/acceptEdits/plan/bypassPermissions/auto).
pub fn mode_wanted(mode: Option<&str>) -> &'static [&'static str] {
    match mode {
        Some("plan" | "ask") => &["plan", "read-only", "readonly", "ask"],
        Some("supervised") => &["acceptEdits", "auto-edit", "autoEdit", "default"],
        _ => &["bypassPermissions", "yolo", "full-access", "auto", "build", "default"],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picker_id_names_its_agent_and_model() {
        assert_eq!(parse("acp:gemini").map(|(a, m)| (a.name, m)), Some(("Gemini CLI", None)));
        assert_eq!(parse("acp:opencode/cove/qwen3.5-9b").map(|(a, m)| (a.id, m)), Some(("opencode", Some("cove/qwen3.5-9b"))));
        assert_eq!(parse("acp:nobody"), None);
        assert_eq!(parse("sub-opus"), None);
        assert!(AGENTS.iter().all(|a| !a.argv.is_empty() && !a.sign_in.is_empty()), "every agent starts and says how to sign in");
        let mut ids: Vec<_> = AGENTS.iter().map(|a| a.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), AGENTS.len(), "ids are unique");
    }

    #[test]
    fn modes_hold_for_every_agent() {
        assert!(!allows(Some("ask"), "edit") && !allows(Some("plan"), "execute") && allows(Some("ask"), "read"));
        assert!(allows(Some("supervised"), "edit") && !allows(Some("supervised"), "execute"));
        assert!(allows(None, "execute") && allows(Some("auto"), "delete"));
        assert_eq!(mode_wanted(Some("plan"))[0], "plan");
    }
}

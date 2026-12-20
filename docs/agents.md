# Other coding agents in Cove's threads (2026-12-20)

Cove runs Claude Code, and since 2026-12-20 any coding agent that speaks the
**Agent Client Protocol** (ACP, agentclientprotocol.com): JSON-RPC over the
agent's stdin and stdout, with sessions, streamed replies, tool calls,
permission questions and session reload. Cove is the client. The thread is
Cove's, not the agent's, so one thread can move between agents.

## Which agents, and how each is started

Measured 2026-12-20 against each package's own `--help` and an ACP
`initialize` (table in `app/src/project/agents.rs`):

| Picker name | Started as | Comes from | Signing in |
|---|---|---|---|
| Codex | `codex-acp` | npm `@agentclientprotocol/codex-acp` 2.16.1 | your OpenAI key in Credentials (used automatically), or `codex login` |
| Gemini CLI | `gemini --acp` | npm `@google/gemini-cli` 0.74.1 | `gemini` once in the Terminal (Google login), or `GEMINI_API_KEY` |
| OpenCode | `opencode acp` | the stack, `ml OpenCode` (2.4.4) | `opencode auth login` |
| Qwen Code | `qwen --acp` | npm `@qwen-code/qwen-code` 0.30.8 | `qwen` once, or `OPENAI_API_KEY` |
| GitHub Copilot | `copilot --acp` | npm `@github/copilot` 1.0.129 | `copilot login` |
| Cline | `cline --acp` | npm `cline` 3.0.77 | `cline auth` |
| Goose | `goose acp` | its own installer | `goose configure` |
| Claude Code (ACP) | `claude-agent-acp` | npm `@agentclientprotocol/claude-agent-acp` 0.118.1 | Claude in Credentials |

## Setting one up

1. In the agent pane, open the model picker and choose the agent under
   **Other coding agents · your sign-in**.
2. Send a request. On its first turn Cove installs the agent for your account
   with the stack's Node.js into `~/.local/share/cove/acp` (a minute or two;
   the thread says so). Nothing is installed system-wide, and airgap mode
   installs nothing.
3. If the agent is not signed in, the turn ends with its own words on how to
   sign in. Do that once in Cove's Terminal, then send again. Codex and Qwen
   use the OpenAI key you keep in Credentials without asking.

To install by hand instead (any account with the stack):

```bash
. /opt/ndexr/stack/use.sh && ml nodejs && npm install -g --prefix ~/.local/share/cove/acp @google/gemini-cli
```

## How a turn works

`host/localagent/acp.rs`. The turn starts detached like Claude's, as
`cove acp-turn <spec>`:

1. `initialize`, then `session/load` with the thread's last session on that
   agent (its replayed history is not written again), or `session/new`.
2. The agent's own mode is set from Cove's mode (OpenCode `plan`/`build`,
   Claude `plan`/`acceptEdits`/`bypassPermissions`), and its model when one
   was picked (`acp:opencode/<provider>/<model>`).
3. `session/prompt` with the mode's brief and the request. Text, tool calls
   and plans stream into the turn's file as Cove's own lines, read back by
   `acp::events` for the thread.
4. Permission questions are answered by the mode: Plan and Ask allow reading
   only, Supervised allows everything but commands, Auto and Presenting allow
   all. A refusal shows in the thread as "refused in Ask mode · ...".

Stop ends the agent's process group, as for Claude.

## Switching agents inside a thread

Agents cannot read each other's sessions. When a thread's next turn goes to
an agent that has not seen its latest turns, Cove puts a **handoff** in front
of the request: what was asked, the last reply and the tools used for each
turn it missed, oldest first (at most 16,000 characters, newest kept). The
bubble shows only your words, and each turn names the agent that answered it.
This works for every engine: Claude Code, Codex, OpenCode, the local models
and the ACP agents, on your own computer and on ndexr's servers.

## Not yet

- No agent writes through Cove's editor: they edit files on disk, and the
  editor reloads them as it does for Claude.
- Cove's own MCP tools are not passed to ACP agents (`mcpServers` is empty).
- An agent's own model list is not shown in the picker; name one with
  `acp:<agent>/<model>`.

## What has run for real (2026-12-20)

- **Claude Code over ACP** (`claude-agent-acp` 0.118.1, the operator's own
  sign-in): `a_real_turn_over_acp` with `COVE_ACP_LIVE=acp:claude` passes.
  Two turns: the agent reads `note.txt` (the tool line says "Read note.txt"),
  answers, and the second turn reloads the same session without its history
  written into the thread again. 38 s.
- **OpenCode over ACP** with the local `qwen3.5-9b`: a turn completed through
  the probe script. Through Cove's client the session opens; the turn itself
  waited behind another request holding the model server's only slot for over
  30 minutes, so it is not yet measured end to end. OpenCode sometimes answers
  the first `session/new` with `CatalogNotReady`; Cove asks again every 2 s
  for up to 20 s.
- **Codex, Gemini CLI, Qwen Code, GitHub Copilot, Cline:** the handshake
  (`initialize`) answers, and each asks for its sign-in. No turn has run,
  since that needs each one's account.
- **Goose:** not installed or probed.

Run the live test with any agent this account has signed in to:

    COVE_ACP_LIVE=acp:<agent> cargo test -- a_real_turn_over_acp --include-ignored

# Competitors, and where Cove stands against them

Brought by the operator on 2026-12-01: an outside assessment of who Cove
competes with, written "from previous discussions, not a fresh audit of
production code". This file keeps its landscape and checks its
recommendations against the code. The competitor claims are the assessment's
own and have **not** been verified here. Measure before quoting any of them.

## Positioning: unchanged

The assessment suggests the tagline "a persistent software workspace for humans
and AI agents". Cove's CLAUDE.md sets the line instead, and it stands: *a system
for building and managing extreme numbers of scientific applications ... from
kernel to user, immutable over time*. Agents are how a person builds, not the
pitch. Both agree on one point: do not sell Cove as another AI IDE. That market
is crowded and commoditised, and Cove is not an R and Python IDE.

## Who it named

The threats, ranked by strategic threat:

| # | Competitor | Overlap |
|---|---|---|
| 1 | Replit | browser IDE, agents, collaboration, hosting |
| 2 | Cursor | AI-native editing, cloud agents |
| 3 | GitHub Codespaces + Copilot | environments, repositories, automation |
| 4 | Google Antigravity | agent orchestration, browser verification |
| 5 | Ona (formerly Gitpod) | cloud environments, background agents |
| 6 | Devin / Windsurf | autonomous engineering |
| 7 | Coder | self-hosted development infrastructure |
| 8 | Posit | scientific computing, packages, publishing |
| 9 | Lovable | prompt-to-application |
| 10 | Bolt | browser development and deployment |

The three it says to watch: **Replit** (application ownership), **Antigravity**
(agent orchestration), **Ona** (persistent computing infrastructure).

Posit is the one already in Cove's plan: beat what it offers, depend on it for
nothing (`customers-and-plan.md`). The criticism of Posit, graded and turned on Cove itself, with
what to build from it: `posit-brief.md` (2026-12-03). The Regeneron path competes with Posit
Workbench and Connect head-on.

## The eight differentiators it recommends, measured (2026-12-01)

| Differentiator | Cove today | Evidence | Gap |
|---|---|---|---|
| Persistent project environments | **Yes.** A project is a live domain at its own https address, running after the agent session ends; versions every save | `app/src/host.rs` `domain_at`; autosave dev-NNNN versions + S3 | none named |
| Model independence | **Partial.** Claude and Codex run as local agents; OpenAI and Amazon Bedrock as providers. No Gemini | `app/src/host/localagent.rs`, `host/localagent/codex.rs`; 49 Bedrock/Vertex references | Gemini; one project worked by two agents at once is untested |
| Reproducible software | **Yes, and the strongest.** Source-built stack on CVMFS (3,893 packages on 2026-11-20), easyconfigs, images per project | `docs/stack-knowledge.md`, `docs/container-images.md`, `docs/deployment-record.md` | measured gaps are listed in stack-knowledge.md |
| Application ownership | **Partial.** Container image pull (`ndexr image pull`, Apptainer); custom .com domains exist on the platform (operator-provisioned) | `app/src/ui/ide/settings_tab.rs:729` | no custom-domain step in Cove; private GitHub export waits on a token |
| Continuous maintenance | **Thin.** Dream runs on exec only, twice a day; referrals route findings between domains | dream.exec.ndexr.io `dream/schedule.sh`; `domain_referrals` | no background agent per customer project |
| Scientific computing | **Yes.** R, Python, Julia, Rust and compiled languages; 68 starters across 37 language/framework pairs | `app/src/project/starters.rs` | 4 starters wait on the stack |
| Cross-project intelligence | **Partial.** Exec works across every site; the atlas maps every package and owner | `app/src/ui/atlas.rs`, `atlas/owners.rs` | nothing tells a project which other projects share its components |
| Integrated education | **Partial.** learn.ndexr.io lessons run in a split screen with a live workspace | learn.ndexr.io CONTEXT.md | lessons are not inside Cove itself |

## What this suggests doing next

Ordered by how much each closes on the three to watch. Not yet agreed with the
operator.

1. **Ownership (vs Replit):** a "Use your own domain" step in Cove, and the
   private GitHub export (needs the token). Image pull already exists.
2. **Background maintenance (vs Ona):** dream-style scheduled runs per project,
   off by default, reporting through Messages. Reuse the limits in dream.exec.ndexr.io/dream/schedule.sh.
3. **Second agent on one project (vs Antigravity):** Claude and Codex are both
   wired. Prove that two can work one domain without clobbering each other
   before claiming orchestration.

## Progress

Moving gradually (operator, 2026-12-01: "move gradually in this direction with
cove.ndexr.io, ndexr.io"). One step at a time, each shipped and checked before
the next; a claim goes on ndexr.io only once Cove does it.

- 2026-12-01 · ndexr.io "Why Cove?" leads with the three measured strengths
  (running after the agent stops, rebuild exactly, the agent of your choice) in
  place of "an integrated development environment". Checked on ndexr.io at
  1440 and 390 px.
- Next · "Use your own domain" in Cove. The data model exists
  (user_domains.custom_domain, site_entitlements, billing.ndexr.io site_plans.r);
  connecting is by hand through route.ndexr.io, and no site has one yet
  (2026-12-01). Wait until a paid site plan is live, then automate the connect.


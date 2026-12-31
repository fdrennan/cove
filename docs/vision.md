# An open scientific computing system: the long-term objective

Freddy, 2026-12-05. This is the direction Cove grows in. It is not a plan to rebuild what works:
"lets consider only those which are easy to implement with existing architecture, we arent
trying to rebuild everything". Each step below builds on a part Cove already has.

## Why: one person and all of open source

Freddy, 2026-12-17, in his words:

> Compiling the entirety of CRAN is probably not in everybody's life goals, but for some odd
> reason, it has been one of mine. I think I am beginning to understand why.

> Science has become contingent on compiling scientific software that is statistically sound. You
> can sum up the entire open source science industry on making sure that one idea holds true for
> your external data.

> well the space you can express all of that problem is through a distributed stack through cvmfs
> with gentoo prefix as a base

> the goal is with this modle to start and focus on the expression of scientific software as an
> individual while consuming the entirety of open source software into a medium a single human can
> reason about it

Compiling CRAN was the starting point, not the end. Between a statistical idea and a scientific
conclusion sit compilers, numerical libraries, dependencies and decades of other people's code. Gentoo
Prefix gives control of that userland apart from the host; CernVM-FS carries it, versioned, to any
machine. On that base the whole of open-source science can be built in one place, compared and
questioned, and one person can stand on all of it and express an idea of their own. Compilation is
the prerequisite, verifying the mathematics is the ambition and scientific trust is the purpose. AI
is the instrument; the person stays the author.

The stack this needs, bottom up, and where ndexr stands (measured 2026-12-17):

| Layer | What it gives | Where ndexr is |
|---|---|---|
| CernVM-FS | one versioned tree, mounted anywhere | stack.ndexr.io, revision 126 |
| Gentoo Prefix | a userland independent of the host | own glibc and loader under /opt/ndexr/stack/<triple>/prefix |
| EasyBuild and Lmod | compiled, pinned software behind `ml` | R 4.4.3, 4.5.3 and 4.6.1, foss-2024a |
| CRAN | executable statistical ideas | 16,645 of 25,936 locked packages built or loaded in allpkgs.ndexr.io; set cran-r4.6.1 (17,433 records) building into repo.ndexr.io/env |
| Verification | proofs, numerical checks, comparing packages that claim the same method | nothing yet |
| Research | hypotheses, data, conclusions | Cove projects |

The limit, stated once: this makes correctness investigable. It does not guarantee it. A package
that compiles, passes its tests and reproduces a result can still be wrong.

## The objective, in his words

> Build a unified, open, extensible scientific computing system that connects researchers,
> computational resources, scientific software, data, artificial intelligence and publishing
> within a continuous, reproducible research environment.

> Every result has an inspectable origin. Every computation has a documented environment. Every
> claim has an identifiable evidential basis. Every methodology can be challenged and improved.

**Principles:**
- openness;
- reproducibility;
- interoperability: no single language, framework, hardware, infrastructure or AI provider is
  required;
- scientific integrity: claims stay distinct from assumptions and verified results;
- human authority over decisions, resources and publication;
- collective improvement;
- longevity beyond any one application or provider.

The system must remain fully usable without AI, and must never silently convert uncertainty into
certainty.

## The sections, and where Cove stands (measured 2026-12-05)

Paths are under `app/src/`.

| § | Area | Cove today | The gap |
|---|---|---|---|
| 3 | Unified workspace | Agents (`ui/agent.rs`), editor, consoles, terminal, Files, Data (`ui/ide/db.rs`), Recent sessions, agent threads kept with each save (`project/agent_keep.rs`) | No notebook editor. History is agent threads plus git. |
| 4 | Execution engine | One R session with Python through reticulate, plus Julia and bash, in the stack's modules (`host/kernel.rs`). Interrupt and restart. Background jobs (`host/stack.rs` jobs, shown in Jobs) | No recovery of a crashed kernel's state |
| 5 | Compute | Slurm jobs (`host/slurm.rs`, `ui/ide/jobs.rs`) in picked modules, GPUs where a partition has them. Build machines (`host/boxes.rs`), limits, vitals | No per-job cost. No remote or cloud placement from the job form. |
| 6 | Software ecosystem | The CVMFS stack, `catalog/`, Software and Builds, env sets, version records (`host/record.rs`), stack requests | Old environments are not listed as such |
| 7 | AI orchestration | Claude and Codex (`host/localagent.rs`), MCP server (`server/mcp.rs`), Exec across domains | Local Claude runs `bypassPermissions`. No specialist agents. |
| 8 | Scientific skills | Starters (`project/starters.rs`): apps, not methods | Skills as versioned methods |
| 9 | Knowledge and databases | none | Literature, DOI, scientific databases |
| 10 | Artifacts | Plots, Viewer, Quarto in the Viewer, the Atlas | Artifacts linked back to the code that made them |
| 11 | Provenance | Software versions and fingerprints (`host/record.rs`, `ui/atlas/provenance.rs`). Slurm job records: command, modules, size, and since 2026-12-05 the commit. Saved versions and git. | One record per result: inputs, outputs, environment, run |
| 12 | Verification levels | none | Statuses Proposed → Refuted, only Computed/Reproduced set by the system |
| 13 | Branching | Git window, versions with promotion (`server/versions.rs`) | Comparing runs |
| 14 | Mathematics, proofs | Lean in the stack (build notes); riemann.ndexr.io is its own site | Lean in Cove |
| 15 | Executable publications | Quarto render, Publish to Posit Connect Cloud, project apps at their own address | Papers whose figures cite their runs |
| 16 | Knowledge graph | Recaps and briefs (`host/recap.rs`, `host/brief.rs`) | All of it |
| 17 | Progress | Jobs and their states, Background jobs, Builds | Milestones from evidence |
| 18 | Governance | OIDC and access levels (`server/auth/`), secrets in Secrets Manager (`host/secrets.rs`), shares, audit lines in `server/mcp.rs` | Agent permissions, one audit trail |
| 19 | Community | Stack requests, Messages, referrals | Contributions of skills and methods |

## What is easy on what exists (do these first)

**Done 2026-12-05:**
- Jobs run in picked modules.
- Jobs ask for GPUs where the partition has them (`--gres`).
- Each job records the commit it ran from, with "+dirty" when files had changed (§5, §11).

**Next, each a small change to one existing part:**
- **Run again at its commit.** A job's record has its command, modules, size and commit, so Run
  again can offer that commit too. This is §13's first comparison, on files Cove already keeps.
- **Agents under the project's permission file.** Replace `bypassPermissions` in
  `host/localagent.rs` with the `.claude/settings.json` allow-list Claude Code already reads (§7, §18).
- **A plot's source in its tooltip.** The Viewer knows which run made each plot (`kernel.rs`
  PLOT messages). It names the file and line (§10).
- **Lean from the stack** in a console tab, the way Julia joined, once the stack's Lean module is
  published (§14).

**Not now** (large, or a new system):
- statuses and Reproduce;
- the knowledge graph;
- literature integration;
- skills;
- executable papers.

They stay here as the direction.

## Cove is the backend, and any interface is a client of it (Freddy, 2026-12-31)

> Cove should remain independent of Marcescence. Both the conventional Cove web interface and the
> immersive Marcescence interface should operate against the same persistent backend, permissions
> and project state.

Work begun in a headset goes on at a laptop, and somebody joins from a phone. So:

- Identity, permissions, threads, agents, files, runs and releases belong to Cove. An interface
  keeps none of them, and Cove never needs an interface to be up.
- What a client needs is a call or a file Cove already uses itself, not a copy made for it.
- What Cove keeps only in the browser is lost to every other client. The model and mode picked for
  a project are the first of these (referral 1258).

First client: marcescence.com's Projects page, which lists the owner's projects, reads and writes
their threads, and stops a run. Its ROADMAP.md has the rooms and their order. It will want from
Cove: pictures of a running page, logs and releases, creating a project, and sharing one thread
between people.

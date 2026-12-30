# Posit: what the criticism is worth, and what Cove does about it

Internal. Written 2026-12-03 from an outside essay the operator brought
("the most controversial things about Posit PBC") and asked us to do better
than. The standing direction is unchanged: beat what Posit offers, depend on
it for nothing, and do not pick a public fight (`customers-and-plan.md`,
2026-11-22). This file is for deciding what to build and what to say about
ourselves - never copy for attacking them.

What the essay got wrong in method:
- It mixes documented facts with opinion, then ranks them by significance
  ("very high", "high") with nothing measured behind the ranks.
- It cites sources it could not have checked. Its 2026 Workbench release
  numbers and a "2026" Thulin article are not confirmed here.
- It stops at criticism. For us a criticism is only useful as a buying reason
  our customers have, and a gap in Cove we can close or must admit.

This version does three things. It grades each claim by how well it is
established. It says which of our three customers it matters to. And it
holds Cove to the same test, with the file or measurement that shows where
we stand.

## 1. The claims, graded

**Documented** means a primary source says so. **Argued** means a named
critic's published case. **Unverified** means nothing here checks it.

| # | Claim | Grade | Source |
|---|---|---|---|
| 1 | Positron is under the Elastic License 2.0: source-available, not OSI open source. You may not offer it as a hosted service to others without Posit's agreement | Documented | positron.posit.co/licensing; the Positron GitHub repository |
| 1a | Its R kernel (Ark), language server and formatter are MIT | Documented | Posit's licensing page |
| 2 | RStudio IDE is AGPL-3 | Documented | the RStudio repository LICENSE |
| 3 | Posit became a public benefit corporation in 2020 and renamed itself from RStudio in 2022 | Documented | Posit's own announcements |
| 4 | Workbench's Slurm and Kubernetes launcher is a paid-tier feature | Documented for past releases | Workbench admin guide; the 2026.x numbers the essay cites are unverified |
| 5 | Workbench's RStudio Pro sessions default to Posit Public Package Manager | Plausible; the version cited is unverified | essay only |
| 6 | The tidyverse and Posit's training have marginalised base R and shaped hiring | Argued | Norman Matloff, *The Tidyverse Skeptic* (GitHub) |
| 7 | tidymodels steers statistical practice toward one framework's abstractions | Argued, attribution unconfirmed | a University of Leicester teaching blog post; the essay attributes it to Måns Thulin, 2026, and that is not confirmed here |
| 8 | Posit decides open-source roadmaps without open governance | Argued | 2018 community discussion; true of most company-led projects |
| 9 | Posit is drifting from R toward Python | Argued, weakly | the rename; the essay itself cites continued tidyverse staffing |

The strong ones are 1, 2 and 4: licences and price lists are facts. 6 to 9
are real debates, not findings. Nothing anywhere shows misconduct or illegal
practice, and we should never imply any.

## 2. Which customers each one matters to

Our three customers (`customers-and-plan.md`) have different reasons to care:

- **Regeneron, running Cove themselves.** It must be open source, with no
  licence, account or payment.
  - Claims 1 and 4 are exactly their costs: a hosted IDE they may not
    redistribute, and HPC launch behind a paid tier.
  - Claim 5 is a supply-chain question in a GxP setting: who built this
    binary, and from what?
  - This is the customer for whom the criticism is a purchasing argument.
- **Companies wanting a managed server.**
  - Claim 1 matters indirectly. Nobody but Posit may sell Positron as a
    service, so "Positron, hosted for you" can only come from Posit.
  - The rest is price.
- **People who are not programmers.** None of this matters to them. They want
  the site to work. Do not put licence talk in front of them.

## 3. Cove against the same tests

Each row is the essay's concern turned on us, with what is true today.

| Concern | Cove today | Evidence | Gap or risk |
|---|---|---|---|
| Licence of the IDE | MIT, with no Posit or RStudio code in it | `app/Cargo.toml:6`; `docs/ideas-and-licences.md` | none for Cove itself |
| Licence of what we serve | **Inlet** is our modified RStudio Server, so AGPL. Its Help home links "Inlet Source Code (AGPLv3)" (patch 0017): the recipe, all 22 patches, build logs and reproduction inputs per build, on the public stack records | `docs/compliance/latest.md` checks `inlet.source-offer` (HTTP 200, running build listed), `inlet.records-match-install` (24 files byte-for-byte), `inlet.upstream-source` (sha256 pinned) daily; fetched again 2026-12-04: 200 | none; the compliance timer must keep running |
| Positron | Not hosted anywhere since 2026-10-29, because ELv2 bars hosting it for others | CLAUDE.md, the Positron paragraph | none; keep it that way |
| HPC launch as a paid tier | Jobs tab (2026-12-04): a project's script goes to Slurm with `sbatch`, as the person, in the project's folder, with its stack loaded; state, output, cancel, run again. No price gate | `app/src/host/slurm.rs`, `app/src/ui/ide/jobs.rs`; live test on this box's cluster; job 99 submitted through cove.ndexr.io's API as freddy-test ran as freddy-test, exit 0 | Consoles and apps do not run on compute nodes yet, only batch jobs. No Kubernetes |
| Reports on a schedule, a reason to need Connect | Jobs › Schedules (2026-12-30): any command of a project runs by the clock in its own time zone and modules, on a server with every window closed (a desktop Cove, while it is open); each run keeps its output, exit code and commit; failures go to a Slack, Mattermost or Teams webhook | `app/src/host/schedule.rs`, `app/src/ui/ide/schedules.rs` | One machine: it does not run while that machine is off (one late run after). No email. No versioned page of past reports |
| Who builds the binaries | The stack is built from source on our boxes, about 3,900 packages (2026-11-20) on CVMFS. R and Python go to repo.ndexr.io first, then CRAN and PyPI, with no PPM. The atlas marks any binary built elsewhere | `docs/stack-knowledge.md`; memory "repos ndexr first"; `app/src/ui/atlas/provenance.rs` | We are now the single distributor that point 5 worries about. The answer has to be reproducible builds from public recipes, not trust in us |
| Swapping the vendor out | A project's scripts pick ndexr, EESSI or Compute Canada (`COVE_STACK`, else the first mounted) and map module names across them | `app/templates/starters/_cove/stack.sh`; `app/src/host/stacks.rs` | Cove's own code still names `/opt/ndexr/stack` on 75 lines in 16 files (counted 2026-12-04). No run on EESSI has been shown: neither /cvmfs repository is mounted on this box |
| Leaving Cove | A project is a folder; `.cove/up.sh`, `down.sh`, `build.sh` run it with no Cove | README "Leaving Cove" (2026-12-04): a copy of amelia.ndexr.io, empty environment, no Cove: `/health` 200, page served, `down.sh` freed the port | none |
| Governance | One company and one operator decide. Same as Posit | — | Same weakness. MIT makes forking possible, but that is not governance |
| Model dependence | Agents run on Anthropic, OpenAI or the customer's own Bedrock | `app/src/host/localagent.rs`; Bedrock provider | Fine; the customer can hold the key and the account |

## 4. What to build, in order

The essay's best line is "the IDE is replaceable; the environment is the
product". That is Cove's own architecture, so the work is to make it true
everywhere and provable.

1. **A Slurm launcher in Cove, free, for self-hosted Cove.**
   - Batch jobs: done 2026-12-04 (the Jobs tab).
   - Left: a console or an app on a compute node (`srun --pty` behind the
     console; up.sh under `sbatch` with the port proxied back), the part of
     Workbench's launcher Regeneron would use interactively.
2. ~~Close the Inlet AGPL question.~~ Already closed, and checked daily
   (§3). This brief first listed it as open without looking; corrected
   2026-12-04.
3. **Any stack, shown.**
   - Projects choose their stack (2026-11-26), and the consoles follow the
     choice since 2026-12-04 (`host/envs.rs` `entry`, `programs`; tested on a
     stand-in stack with no ndexr env sets). The 75 lines that name
     `/opt/ndexr/stack` turned out to be tests, setup text for mounting our
     stack, and platform-only operator code; none stops another stack.
   - Left: one starter and one console brought up on a box with EESSI really
     mounted, recorded like the "Leaving Cove" check.
4a. **Per-package records:** referred to ndexr.ndexr.io (#1024, 2026-12-04):
   source URL, sha256 and build log for every package an env set builds.
   Modules have them already (`host/patches.rs`).
4. **Prove where the packages came from.**
   - For every package served from repo.ndexr.io, link the public recipe and
     source it was built from (`stack-sources-public`).
   - Make one R package rebuildable bit for bit, as the demonstration.
5. ~~"Leaving Cove"~~: done 2026-12-04, README.md "Leaving Cove", with the
   measured run.
6. **A plain licence promise** in the README: "Cove stays MIT. No released
   version will be relicensed, and no feature will move behind a paid
   licence." Drafted and held back: it binds the company in public (the README
   is mirrored to GitHub hourly), so it waits for the operator's yes.

## 5. What we say, and what we don't

- **Say, about ourselves:** MIT and no licence fee. Runs on your own
  servers. Your cluster and your stack. Every package from public source.
  Projects that run without Cove.
- **Never say:** anything about Posit's motives, conduct or ethics. Never
  claim a rival is "not open source" in our own copy. Name the licence (ELv2)
  if asked, and leave the judgement to the reader.
- **On rankings:** where a comparison table is needed (Regeneron's
  evaluation), compare features and licences line by line from primary
  sources, dated, the way §1 grades them. No "significance" scores.

## Sources checked for this brief
- [Positron licensing](https://positron.posit.co/licensing)
- [Positron repository](https://github.com/posit-dev/positron)
- [DevClass on Positron's preview and licence](https://devclass.com/2024/07/01/posit-releases-public-preview-of-positron-next-gen-data-science-ide-promises-rstudio-will-continue/)
- [Elastic License 2.0](https://www.elastic.co/blog/elastic-license-v2)
- [University of Leicester teaching blog, on not using tidymodels](https://staffblogs.le.ac.uk/teachingr/?p=123): author not confirmed
- Matloff, *The Tidyverse Skeptic* (github.com/matloff/TidyverseSkeptic): cited by the essay, not fetched here

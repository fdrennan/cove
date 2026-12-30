# The enterprise review, checked against Cove (2026-12-30)

The operator brought an outside AI review: ndexr "needs to evolve from a
fast-moving, founder-led open-source tool into a verifiable, enterprise-ready
platform". Each claim is set beside the code below. What it says about markets
and buyers is its own and was not verified.

## Product gaps

| The review asks for | Cove today | Evidence | Verdict |
|---|---|---|---|
| Scheduled reports and ETL, with alerts | Yes, since 2026-12-30: Jobs › Schedules. Output, exit and commit kept, failures to a webhook. No email, no steps that depend on each other | `app/src/host/schedule.rs`, `app/src/project/cron.rs` | Closed |
| Streamlit hosting | Yes; also Dash, Bokeh, Panel, FastAPI, Flask | `app/src/project/starters.rs`, ndexr.io/compare/posit-connect/ | Out of date |
| Shiny for Python and Gradio | Shiny for Python and vetiver for Python are starters since 2026-12-30 (shiny 1.6.0 and vetiver 0.2.6 are in the Python 3.13.15 set). Gradio is not in the set | `app/src/project/starters.rs`; both run and driven in Chrome 2026-12-30: slider, reload on save, `/predict` | Gradio is the **real gap**, in the stack (#755 to ndexr.ndexr.io) |
| Slurm | Batch jobs yes. No console or app on a compute node | `app/src/host/slurm.rs`, `docs/posit-brief.md` §3 | Half true |
| Kubernetes | None | `app/src/server/multiuser.rs` line 60 | **Real gap** |

## Governance

| The review asks for | Cove today | Evidence | Verdict |
|---|---|---|---|
| Single sign-on | OpenID Connect. No SAML | `app/src/server/auth/oidc.rs`; no "saml" in `app/src` | Partly there |
| Roles | Administrators; per-project shares (read, write, edit); access level per app | `app/src/host/shares.rs`, `server/multiuser.rs` | Partly there |
| Immutable audit trail | A server log appended by root, and a ledger of each person's actions in their own home. Neither is tamper-evident: root can edit the first, the person the second | `multiuser.rs` `audit`, `app/src/host/ledger.rs` | **Real gap** |
| Who ran what, when, on which dataset | A Slurm job records its command, modules, time and commit. No dataset is recorded | `slurm.rs` `JobRecord` | **Real gap** for data |
| Curated package allow-lists | Admins can limit starters, not packages | `app/src/server/starters.rs` | **Real gap** |
| SOC 2 Type II, validation papers | None | - | The operator's decision |

## Risk and adoption

| The review asks for | Cove today | Verdict |
|---|---|---|
| No bundled Postgres or host paths | A self-hosted Cove runs without the ndexr platform or its Postgres (`has_platform`), installed by `install.sh --server` | Mostly out of date for Cove; true of the ndexr platform |
| Helm or Terraform | Neither | True. Helm matters only with Kubernetes |
| More maintainers, SLAs | One operator | True; not code |
| Clearer naming and landing page | - | The operator's decision |

## Order suggested

1. ~~Scheduled runs with failure alerts~~: done 2026-12-30 (Jobs › Schedules).
2. **Tamper-evident audit log.** Each line carries the hash of the one before,
   with a command that checks the chain. Small, and it serves Regeneron.
3. ~~Shiny for Python~~: done 2026-12-30. **Gradio**, once #755 lands.
4. **Package allow-lists**, then a console on a Slurm node.
5. **Kubernetes and SOC 2** when a paying customer asks for them.

Update ndexr.io's compare pages only after each one ships.

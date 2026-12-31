# Local models in Cove: what makes them work

The models on the deployment's own model server (`local:<id>`) run through
OpenCode (`app/src/host/localagent/opencode.rs`). This file records what was
measured, so the defaults follow results and not guesses. Add a dated section
each time a model or the turn changes.

## The box (2026-12-08)

- **Hardware:** RTX 3080 Ti, 12 GB of video memory; 30 GB RAM, about 8 GB free; 24 cores.
- **Model server:** `ndexr-models.service`, llama-server router on 127.0.0.1:8090. Presets are in `~/.local/state/ndexr/models.ini`: one slot, a 64k context, and each model's vision projector (`mmproj`).
- **Paused for a game (2026-12-30):** `marcescence-max` stops the service and answers on its port, 503 with `{"error":{"type":"paused","message":...},"data":[...]}`. Cove lists the models as disabled and starts no turn on them (`models.rs` `paused_in`). Anything else that takes the card can answer the same way.
- **Models that fit:**
  - qwen3.5-9b (Q4_K_XL, 5.7 GB);
  - gemma-4-e4b (Q4_K_M, 4.7 GB);
  - LFM2.5-24B-A2B (Q3_K_XL, 10.4 GB) is on disk and not yet measured.
- **Model that doesn't fit:** Qwen4-35B-A3B (30 GB) ran at 0.5 tok/s on 2026-12-05.

## What a turn gets

1. **Cove's rules for the mode** (`rules()`): do the work with tools in Auto and Supervised, describe it in Plan and Ask, never hand over commands, and never end on "I will".
2. **A brief of this project:**
   - its framework, build command, port and health URL, and logs, read from `.cove/app.env`;
   - its docs, with "read the framework's doc before writing code with it";
   - how to use `ml` and `ndexr-media`.
3. **The project's `AGENTS.md` and `CONTEXT.md`** as instructions, when they are 24 KB or less.
4. **After a turn that changed files** (Auto and Supervised), Cove runs `.cove/build.sh`, restarts an app on a port and waits for its health URL, then opens the page with `look`.
   - A failure (build, health, or a page that is blank or has browser errors) goes back to the model with the error, at most three times, with a note in the thread.
   - A pass sends the model the page's text and screenshot beside the request: "if anything I asked for is missing, fix it; if it is all there, say what you saw".
   - Each `opencode run` stops calling tools after 60 rounds (`STEPS`) and has to answer.
5. **`look URL`** is on the turn's PATH (`opencode/look.mjs`): headless Chrome from the stack. It prints the page's text, every browser error (4xx/5xx responses, failed loads, exceptions, `console.error`) and the path to a screenshot, and exits 1 when the page is blank or has errors.
6. **The node Effect UI starter's build** loads every page module through the page's import map (`scripts/load-check.mjs`). A module that would leave the page blank fails the build.

## 2026-12-08: the Himalaya-map task

- **The task:** "lets convert to create a map of the himalayas instead of this existing default app", on Auto.
- **Where it ran:** a throwaway copy of the node Effect UI starter, with the exact script and rules Cove generates.

| | gemma-4-e4b | qwen3.5-9b |
|---|---|---|
| Before the brief and check (live testappa thread) | Rewrote App.ts from memory, deleted Meter.ts/Log.ts, never built, said "complete"; page blank | not run |
| Read CONTEXT.md / docs/effect-ui.md | no / no | yes / yes |
| Built during its turn | no | 4 times, fixing an error after each |
| Restarted and checked the app itself | no | yes (health, page, app.log) |
| Cove's check after the turn | passed (it only added an `img`) | passed (`load-check: 2 modules load`) |
| What it made | wrote a text prompt into `Himalaya_map_image.png` and said it generated an image | Leaflet map from the vendored copy, peaks as markers |

Without a brief, the old build passed gemma's broken App.ts (`node --check` only). The new load check fails it:

```
load-check: static/js/App.js: Cannot read properties of undefined (reading 'context')
```

The untouched starter loads all 4 modules.

**Decision:** `COVE_MODELS_DEFAULT=qwen3.5-9b` in `cove-onprem-multiuser`'s models.conf drop-in. A new thread with no model chosen starts on qwen. In name order it had started on gemma.

## 2026-12-08: looking at the live page

The same task with qwen3.5-9b, on the same throwaway copy, three runs.

1. **Before the look step:** the build passed, the page had its title and no errors, and qwen said the map was done. The screenshot showed a header and an empty page, with no map.
2. **With the look step, continuing that session:**
   - shown the screenshot beside the request, qwen wrote "the map content isn't displaying" and went back to work;
   - it then ran `look` itself after its changes, 6 times before I stopped it;
   - the page went blank with "Browser errors: none". The starter's `main.ts` ran the app with `Effect.runFork`, and a failed mount went nowhere.
   - The fix is in the starter: `Effect.runPromise(...).catch` writes the failure to the console and the page. The same tree now reads `The app failed to start: Service not found: app/Peaks`.
   - That pass ran 137 tool calls with no step cap, which is why `STEPS` exists.
3. **Clean run with every fix** (`STEPS` 60, the new `main.ts`):
   - 4 passes, 248 tool calls, 43 minutes, no `look` (there was never a build to look at);
   - the build failed every time on Effect UI calls (`Query.Tag(...) is not a function`);
   - the thread ended on Cove's "still fails after three tries" note, not on "done".

**What this shows:**
- The look step does what it is for: the model no longer calls a page done that doesn't show the request, and it checks its own work in a browser.
- It cannot make a 9B model write Effect UI. On this framework qwen spends its passes guessing the API (imports, `Query.Tag` vs `Query.Service`) despite the doc.
- For non-trivial Effect UI work, a stronger model (Claude, or a larger local one) is the answer. The check only makes the failure honest.

## 2026-12-08: Shiny modules

A module (`APP_KIND=module`) is served by the platform's console, which hot-reloads it and, when a reload fails, keeps the last good copy serving at HTTP 200. Only the owner sees the banner, so a page check alone passes a broken edit.

- **The build loads the module** (`templates/starters/_r/build.sh`): `box::use` from `src/` as `app.r` does, then `ui_module()` rendered once, with Postgres pointed at a closed port so a build never touches the platform's data.
  - All 15 module projects with that build layout pass it, in 3-6 s each.
  - Planted errors each fail with their reason: a bad top-level import ("does not load (the live site keeps serving the last copy that did)"), a bad import inside `ui_module` ("loads, but its page fails to render: name "uiOutputt" not exported by "shiny""), and a missing export.
  - Existing projects keep their own copy: none of the 203 `.cove/r/build.sh` files was byte-identical to the old template, so none was overwritten.
- **`look` opens the module at `https://<folder name>/`** through this computer's nginx (`LOOK_RESOLVE`): nginx and its gate included, 4.0 s against 21.7 s through the tunnel.
  - A site that redirects to a sign-in exits 2 at once ("not looked at"), never "broken".
  - A 503 (a cell that is starting) is loaded again for up to 40 s before judging.
  - Checked on r-module.apps.ndexr.io with Cove's own generated `site` and `check`.

**Still open:**
- **The other starters** don't yet surface startup errors in the browser the way the node Effect UI one does. `look` still catches a blank page there, but without the reason.
- ~~Apps that are not on a port are built but not looked at.~~ Done 2026-12-08, below.
- **Not yet measured:** LFM2.5-24B-A2B; the other four tasks in the plan (add a field, fix a planted error, an icon with ndexr-media, a Plan-mode answer); an R Shiny starter.

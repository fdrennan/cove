# Slide deck (Quarto) · __HOST__
A Reveal.js slide deck written in Quarto with R, started in Cove. Whatever this deck is told to be about replaces the sample slides. Once it has a subject,
change this file's first line from "Slide deck (Quarto)" to its name and rewrite this paragraph.

## Files
- index.qmd - the deck: `##` starts a slide, `#` a section; R chunks run on render
- custom.scss - the deck's colours and type (Quarto's Reveal.js theme variables)
- app.env, build.sh, up.sh, down.sh, run.sh, env.sh - how the app is checked,
  started and stopped

Logging: r/log.r (log$log_info), one format across languages; LOG_LEVEL=DEBUG for more.

## Writing slides
- Speaker notes: a `::: notes` block on the slide; press S in the deck for the speaker view.
- One point at a time: wrap a list in `::: {.incremental}`, or a phrase in `[...]{.fragment}`.
- Two columns: `:::: {.columns}` holding two `::: {.column width="50%"}` blocks.
- A slide's background: `## Title {background-color="#1f3a5f"}` or `{background-image="images/x.png"}`.
- Keys in the deck: arrows move, F full screen, O overview, S speaker view.
- Quarto's guide: https://quarto.org/docs/presentations/revealjs/

## Seeing a change
`quarto preview` renders the deck again on every save and reloads the open page.
Packages come from the stack: env/r4.6_py3.13-release (`ml env/r4.6_py3.13-release`); APP_NEEDS in app.env names them, and env.sh refuses to start without them.

## Presenting
Cove's Presenting mode, with Listen on, keeps the deck in step with a live talk: the agent moves to the slide being spoken about or makes the one small change asked for.

## Paths nginx keeps for itself
A request to /vendor/, /images/, /css/, /javascript/, /shared/, /sites/,
/uploads/, /videos/ or /domains/ never reaches this app on the web, though it works
on 127.0.0.1.

## Auth
Set under Project > Access in Cove. The server listens on 127.0.0.1 only; nginx in
front decides who reaches it.

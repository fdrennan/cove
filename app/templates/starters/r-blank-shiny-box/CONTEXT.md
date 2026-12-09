# __HOST__

One Shiny site that holds many apps, built from box modules. The home page has
a card for every app, and each app has a page of its own. An app is one file
in `src/r/apps/`: adding the file adds the app, and nothing else names it.
Everything is imported with `box::use` - never `library()`. It runs as its own
server (`shiny::runApp`) on the port in `.cove/app.env`, with R, shiny and box
from the ndexr stack.

## Files
- app.R - the entry: box.path, the css and js folders, then `main$ui` / `main$server`
- src/r/main.R - the site: the bar of apps, the home page's cards, a page per app
- src/r/apps/ - the apps, one box module each, all the same shape:
  `title`, `about` (one line), `ui(id)` and `server(id)`, each exported
  - scatter.R - random points, as many as a slider says
  - notes.R - short notes, kept while the page is open
- src/r/packages/ - code the apps share, one box module per file
  - registry.R - finds the apps in src/r/apps/
- src/css/style.css - the look, served at `app-css/`
- src/js/app.js - browser code, served at `app-js/`
- src/js/cove-source.js - tells Cove which file draws the page on screen, so
  Cove's Files and Editor follow the App: every page is marked
  `data-cove-source="<its file>"` and `data-cove-page`
- r/log.r - Cove's logger
- .cove/ - how Cove builds, starts and stops it (APP-CONTRACT.md)

## Adding an app
Copy `src/r/apps/scatter.R` to `src/r/apps/<name>.R`, change its `title`,
`about`, `ui` and `server`. Code two apps need goes in `src/r/packages/`, and
both import it with `box::use(src/r/packages/<file>)`.

Logging: r/log.r (log$log_info, log_fn in every ui/server), one format across languages; LOG_LEVEL=DEBUG for more.

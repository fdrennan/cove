#!/usr/bin/env bash
# Serve __HOST__ on 127.0.0.1:$PORT (APP_PORT in app.env), in the foreground.
# up.sh runs this in the background. shiny::runApp finds app.R here.
set -euo pipefail
cd "$(dirname "$0")"
. ./env.sh

# shiny.autoreload: an edit to any .r, .css, .js or .html under the project
# reloads the app and every open page. Without it runApp re-reads app.R only
# when app.R itself changes, so edits to r/*.r modules never reached the page
# (fire-indicators, 2026-12-03: "I have to refresh every time"). Hidden folders
# such as .cove/stage are not watched: build there, move into place, one reload.
exec Rscript -e 'options(shiny.autoreload = TRUE, shiny.autoreload.pattern = "\\.(r|R|css|js|html?)$"); shiny::runApp(".", host = "127.0.0.1", port = as.integer(Sys.getenv("PORT")), launch.browser = FALSE)'

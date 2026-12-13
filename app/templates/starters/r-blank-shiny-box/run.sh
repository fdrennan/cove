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
# Without the watcher package shiny lists every file under the project twice a
# second, so a large tree keeps it off: allpkgs.ndexr.io, 1.06 M files under
# it, sat at 81% CPU for 11 hours (2026-12). Past 5,000 files Up brings an edit live.
n=$(find . -name '.*' ! -name . -prune -o -type f -print 2>/dev/null | head -n 5001 | wc -l) || true
COVE_AUTORELOAD=1
if [ $((n)) -gt 5000 ]; then
  COVE_AUTORELOAD=0
  echo "[cove] autoreload off: over 5,000 files under the project; Up brings an edit live"
fi
export COVE_AUTORELOAD
exec Rscript -e 'options(shiny.autoreload = Sys.getenv("COVE_AUTORELOAD") == "1", shiny.autoreload.pattern = "\\.(r|R|css|js|html?)$"); shiny::runApp(".", host = "127.0.0.1", port = as.integer(Sys.getenv("PORT")), launch.browser = FALSE)'

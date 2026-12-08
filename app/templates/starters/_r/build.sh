#!/usr/bin/env bash
# Build: a Shiny module is served by the platform's console pool, so there is
# nothing to compile or start. What a broken save hides is checked here: the
# router keeps the last good copy serving at HTTP 200 when a module fails to
# load, and shows why only to its owner. So this loads module.r the way the
# router does (box::use from src/) and renders its page once. A parse check
# alone passed a module whose import named nothing (2026-12-08).
#
# The page renders with Postgres pointed at a closed port: a build never
# reads or writes the platform's data, and the shared shell renders without it.
#
#   ./build.sh
set -euo pipefail
cd "$(dirname "$0")"

if [ -r /opt/ndexr/stack/use.sh ]; then
  set +u
  . /opt/ndexr/stack/use.sh >/dev/null 2>&1
  ml env/r4.6_py3.13-release >/dev/null 2>&1 || ml R/4.6.1-foss-2024a >/dev/null 2>&1 || true
  set -u
fi
command -v Rscript >/dev/null || { echo "no Rscript: run where /opt/ndexr/stack is mounted" >&2; exit 127; }
Rscript -e 'invisible(parse("module.r"))'

# The platform's src/ is the folder above domains/ that holds r/prelude.
here=$(pwd -P); src=$here
while [ "$src" != / ] && [ ! -f "$src/r/prelude/prelude.r" ]; do src=$(dirname "$src"); done
case "$here" in
  "$src"/domains/*) ;;
  *) echo "build: module.r parses (not loaded: no platform src/ above this folder)"; exit 0 ;;
esac
rel=${here#"$src"/domains/}

cd "$src"
R_BOX_PATH="$src" POSTGRES_HOST=127.0.0.1 POSTGRES_PORT=1 POSTGRES_DIRECT_HOST=127.0.0.1 POSTGRES_DIRECT_PORT=1 \
  timeout 300 Rscript --no-init-file - "$rel" 2>&1 <<'R' | grep -v '^<pool>'
parts <- strsplit(commandArgs(TRUE)[1], "/")[[1]]
host <- parts[length(parts)]
fail <- function(what, e) {
  cat(sprintf("build: module.r %s: %s\n", what, conditionMessage(e)))
  call <- conditionCall(e)
  if (!is.null(call)) cat(sprintf("  in: %s\n", paste(deparse(call, nlines = 2L), collapse = " ")))
  quit(status = 1L, save = "no")
}
tryCatch(eval(parse(text = sprintf("box::use(m = domains / %s / module)", paste(sprintf("`%s`", parts), collapse = " / ")))),
         error = function(e) fail("does not load (the live site keeps serving the last copy that did)", e))
for (f in c("ui_module", "server_module"))
  if (!is.function(m[[f]])) fail("is missing an export", simpleError(sprintf("no %s(); the router calls ui_module(id, request) and server_module(id, ...)", f)))
req <- new.env()
req$HTTP_HOST <- host; req$PATH_INFO <- "/"; req$QUERY_STRING <- ""; req$HTTP_COOKIE <- ""
html <- tryCatch(as.character(htmltools::renderTags(m$ui_module(host, req))$html),
                 error = function(e) fail("loads, but its page fails to render", e))
cat(sprintf("build: module.r loads and its page renders (%d characters)\n", nchar(html)))
R
exit "${PIPESTATUS[0]}"

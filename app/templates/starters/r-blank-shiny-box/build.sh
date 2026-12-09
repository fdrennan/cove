#!/usr/bin/env bash
# Build: check app.R and every module under src/r/ parse, so up fails here,
# with a reason, rather than on the first visit.
#
#   ./build.sh
set -euo pipefail
cd "$(dirname "$0")"
. ./env.sh

Rscript -e 'f <- c("app.R", list.files("src/r", "[.][rR]$", recursive = TRUE, full.names = TRUE)); for (x in f) invisible(parse(x)); cat("build:", length(f), "files parse\n")'

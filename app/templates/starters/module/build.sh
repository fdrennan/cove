#!/usr/bin/env bash
# Build: check module.r parses, so up fails here, with a reason, rather than
# on the first visit.
#
#   ./build.sh
set -euo pipefail
cd "$(dirname "$0")"
. ./env.sh

Rscript -e 'invisible(parse("module.r"))'
echo "build: module.r parses"

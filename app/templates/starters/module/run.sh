#!/usr/bin/env bash
# Serve __HOST__'s module.r on 127.0.0.1:$PORT (APP_PORT in app.env), in the
# foreground, on a Cove without ndexr's platform: the platform's R would serve
# a Shiny module, and here nothing else does. .cove/r/serve.R stands in for
# the three platform pieces a module uses (.cove/r/shim). up.sh runs this in
# the background.
set -euo pipefail
cd "$(dirname "$0")"
. ./env.sh

exec Rscript .cove/r/serve.R

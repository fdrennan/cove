#!/usr/bin/env bash
# Serve __HOST__ on 127.0.0.1:$PORT (APP_PORT in app.env), in the foreground.
# up.sh runs this in the background. uvicorn restarts it on every save.
set -euo pipefail
cd "$(dirname "$0")"
. ./env.sh

printf '%s INFO    [app] __HOST__: vetiver API starting on 127.0.0.1:%s\n' "$(date -u '+%Y-%m-%d %H:%M:%S')" "$PORT"
exec python3 -m uvicorn app:app --host 127.0.0.1 --port "$PORT" --reload --log-level warning

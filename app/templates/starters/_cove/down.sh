#!/usr/bin/env bash
# Down: stop what .cove/up.sh started (its whole process group), TERM then
# KILL. Already down is success.
#
#   .cove/down.sh
set -euo pipefail
cd "$(dirname "$0")/.."
. .cove/app.env

# Kept up by a systemd user unit (scripts/new-rust-app.sh installs one: restart
# on crash, start at boot): stop the unit, or it starts the app again 3 s after
# any kill and Down reads "not running" while the old code serves (#992).
unit="app-$(basename "$PWD").service"
if systemctl --user cat "$unit" >/dev/null 2>&1; then
  systemctl --user stop "$unit"
  rm -f .cove/run/app.pid
  printf '%s %-7s [cove] %s\n' "$(date -u '+%Y-%m-%d %H:%M:%S')" INFO "stopped ($unit)" >>.cove/run/app.log 2>/dev/null || true
  echo "down: stopped $unit, port ${APP_PORT:-} free"
  exit 0
fi

pid="$(cat .cove/run/app.pid 2>/dev/null || true)"
# No pid file, but something serves the port: stop that process's group. A lost
# pid file made Down say "not running" while the app served (2026-12-03).
if [ -z "$pid" ] || ! kill -0 "$pid" 2>/dev/null; then
  held="$(ss -ltnpH "sport = :${APP_PORT:-0}" 2>/dev/null | grep -o 'pid=[0-9]*' | head -1 | cut -d= -f2)"
  [ -n "$held" ] && pid="$(ps -o pgid= -p "$held" | tr -d ' ')"
fi
if [ -z "$pid" ] || ! kill -0 "$pid" 2>/dev/null; then
  rm -f .cove/run/app.pid
  echo "down: not running"
  exit 0
fi

kill -TERM -- "-$pid" 2>/dev/null || kill -TERM "$pid"
for _ in $(seq 1 10); do
  kill -0 "$pid" 2>/dev/null || break
  sleep 1
done
kill -0 "$pid" 2>/dev/null && kill -KILL -- "-$pid" 2>/dev/null
rm -f .cove/run/app.pid
# Said in the app's log too, as up.sh says its start (up.sh mark).
printf '%s %-7s [cove] %s\n' "$(date -u '+%Y-%m-%d %H:%M:%S')" INFO "stopped (pid $pid)" >>.cove/run/app.log 2>/dev/null || true
echo "down: stopped pid $pid, port ${APP_PORT:-} free"

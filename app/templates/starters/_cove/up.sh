#!/usr/bin/env bash
# Up: start .cove/run.sh in the background and wait until APP_HEALTH answers.
# Already up is success; a module app (APP_KIND=module) is served by the
# platform and has nothing to start. The pid and log live in .cove/run/.
#
#   .cove/up.sh            wait up to 600 s (a first start compiles packages)
#   WAIT=30 .cove/up.sh
set -euo pipefail
cd "$(dirname "$0")/.."
. .cove/app.env

if [ "${APP_KIND:-}" != port ]; then
  echo "up: a ${APP_KIND:-module} app - the platform serves it, nothing to start"
  exit 0
fi
# One start at a time (2026-12-01: every Start or wake while the app was still
# loading launched another copy; ten fought for the CPU and none came up). The
# app itself never holds the lock (9>&- below): fire-indicators' R process held
# it from 12-01 to 12-03 and every later Up waited on it forever.
mkdir -p .cove/run
exec 9>.cove/run/up.lock
flock 9
# Kept up by a systemd user unit (scripts/new-rust-app.sh installs one): start
# the unit rather than a second copy. Two copies fight over the port, and
# without this Up reads "already serving" while the unit keeps old code (#992).
unit="app-$(basename "$PWD").service"
if systemctl --user cat "$unit" >/dev/null 2>&1; then
  systemctl --user start "$unit"
  for ((i = 0; i < ${WAIT:-600}; i++)); do
    if ss -ltn "sport = :$APP_PORT" | grep -q LISTEN; then
      printf '%s %-7s [cove] %s\n' "$(date -u '+%Y-%m-%d %H:%M:%S')" SUCCESS "$unit answering on 127.0.0.1:$APP_PORT" >>.cove/run/app.log 2>/dev/null || true
      echo "up: $unit serving on 127.0.0.1:$APP_PORT (log .cove/run/app.log)"
      exit 0
    fi
    systemctl --user is-failed -q "$unit" && { echo "up: $unit failed; see .cove/run/app.log" >&2; tail -n 20 .cove/run/app.log >&2; exit 1; }
    sleep 1
  done
  echo "up: $unit still starting after ${WAIT:-600} s; follow .cove/run/app.log" >&2
  exit 1
fi
url="http://127.0.0.1:$APP_PORT$APP_HEALTH"
healthy() { curl -fs -o /dev/null --max-time 2 "$url"; }

if healthy; then
  echo "up: already serving on 127.0.0.1:$APP_PORT"
  exit 0
fi
# A copy still starting is held for, not raced.
if [ -f .cove/run/app.pid ] && kill -0 "$(cat .cove/run/app.pid)" 2>/dev/null; then
  echo "up: pid $(cat .cove/run/app.pid) is still starting - holding for it"
  for ((i = 0; i < ${WAIT:-600}; i++)); do
    if healthy; then echo "up: serving on 127.0.0.1:$APP_PORT"; exit 0; fi
    kill -0 "$(cat .cove/run/app.pid)" 2>/dev/null || break
    sleep 1
  done
  if healthy; then exit 0; fi
  if kill -0 "$(cat .cove/run/app.pid)" 2>/dev/null; then
    echo "up: still starting; follow .cove/run/app.log" >&2; exit 1
  fi
  echo "up: the starting copy exited; starting again"
fi
if ss -ltn "sport = :$APP_PORT" | grep -q LISTEN; then
  echo "up: port $APP_PORT is held by a process that does not answer $APP_HEALTH" >&2
  exit 1
fi

mkdir -p .cove/run
log=.cove/run/app.log
# Cove's own lines in the app's log, in the starters' format with [cove]
# (operator, 2026-11-17: "logs arent helpful if they never say anything"):
# when it starts, when it answers, when it stops or exits. The log is kept
# across starts - appended, never overwritten - and past 2 MB its last 1 MB.
mark() { printf '%s %-7s [cove] %s\n' "$(date -u '+%Y-%m-%d %H:%M:%S')" "$1" "$2" >>"$log"; }
if [ -f "$log" ] && [ "$(wc -c <"$log")" -gt 2097152 ]; then
  tail -c 1048576 "$log" >"$log.tmp" && mv -f "$log.tmp" "$log"
fi
mark INFO "up · ${APP_LANGUAGE:-app} · port $APP_PORT"
# The app's own exit is said too. An app that had answered is started again,
# after 2 s and then longer each time it dies young, up to 60 s: a crash took a
# public site down until somebody noticed (2026-12-19). One that never answered
# stays down, and Up says why. down.sh stops the whole group, this shell with
# it, so a stop is not an exit.
rm -f .cove/run/answered
setsid nohup bash -c '
say() { printf "%s %-7s [cove] %s\n" "$(date -u "+%Y-%m-%d %H:%M:%S")" "$1" "$2"; }
wait_s=2
while :; do
  t0=$(date +%s)
  .cove/run.sh; rc=$?
  [ -e .cove/run/answered ] || { say "$([ "$rc" = 0 ] && echo INFO || echo ERROR)" "exited $rc"; exit "$rc"; }
  [ $(( $(date +%s) - t0 )) -lt 60 ] || wait_s=2
  say ERROR "exited $rc - restarting in $wait_s s"
  sleep "$wait_s"
  wait_s=$(( wait_s < 30 ? wait_s * 2 : 60 ))
done' >>"$log" 2>&1 </dev/null 9>&- &
echo $! >.cove/run/app.pid
echo "up: started pid $(cat .cove/run/app.pid), log .cove/run/app.log"

wait_s="${WAIT:-600}"
for ((i = 0; i < wait_s; i++)); do
  if healthy; then
    : >.cove/run/answered
    mark SUCCESS "answering on 127.0.0.1:$APP_PORT after $i s"
    echo "up: serving on 127.0.0.1:$APP_PORT after $i s"
    exit 0
  fi
  if ! kill -0 "$(cat .cove/run/app.pid)" 2>/dev/null; then
    mark ERROR "exited before answering $APP_HEALTH"
    echo "up: the app exited; last lines of .cove/run/app.log:" >&2
    tail -n 20 .cove/run/app.log >&2
    rm -f .cove/run/app.pid
    exit 1
  fi
  sleep 1
done
mark WARN "still starting after $wait_s s"
echo "up: still starting after $wait_s s; follow .cove/run/app.log" >&2
exit 1

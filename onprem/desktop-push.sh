#!/usr/bin/env bash
# Keep the desktop Coves on the test machines current: every release run.sh
# publishes also goes, as the desktop app, to `ssh laptop` and `ssh neo` when
# they answer (operator, 2026-10-18: "those machines need to be able to have
# the desktop version updated because we have to keep testing the desktop
# versions of those").
#
#   onprem/desktop-push.sh all <release-id>     what run.sh fires after a publish
#   onprem/desktop-push.sh laptop|neo|cell [id] one machine, by hand
#   onprem/desktop-push.sh status               where each machine is
#
# laptop  x86_64 Linux (Gentoo since 2026-11-19). Built HERE (build-linux.sh:
#         glibc 2.28 via zigbuild, with this host's WebKitGTK for the App panel
#         - the laptop has neither zig nor the dev libs). Installed per user
#         (~/.local, the tarball's install.sh): one build per architecture,
#         no .deb (operator, 2026-11-19: "dont need ubuntu specific version
#         instead we just build by arch").
# cell    every account's cell: the WEBVIEW=0 server build (a cell has no
#         GTK/WebKit), at app/dist-cell/linux-x86_64/cove.tar.gz. ood-sync-users
#         (each minute, user-provision.sh ndexr_cell_tools_ensure) publishes it
#         to the cells' /opt/ndexr/cove on change; a cell starts it at boot.
#         Without it no cell had a Cove server and the desktop app could not
#         connect (2026-11-02).
# neo     macOS arm64. Built THERE (neo.svbt.ndexr.io/neo/build-desktop.sh,
#         Apple silicon only) and installed as /Applications/Cove.app.
#
# Releases come every save, so each machine has one runner (flock) and a
# "wanted" release: a burst of saves is one build, of the newest. A machine
# that does not answer is skipped quietly; the next release tries again. A
# running Cove is never quit - the new one is on disk for its next launch.
set -uo pipefail

here="$(cd "$(dirname "$0")/.." && pwd)"
app="$here/app"
domains="$(cd "$here/.." && pwd)"
state="${XDG_STATE_HOME:-$HOME/.local/state}/cove-desktop"
mkdir -p "$state"
SETTLE="${SETTLE:-120}"

log() { echo "$(date -u +%FT%TZ) $*" >> "$state/$host.log"; }

status() {
  for h in laptop neo cell feed; do
    if [[ -f "$state/$h.json" ]]; then cat "$state/$h.json"; echo; else echo "{\"host\":\"$h\",\"state\":\"never built\"}"; fi
  done
}

# {host, release, state, at, note} - what Cove or a person reads.
mark() {
  printf '{"host":"%s","release":"%s","state":"%s","at":"%s","note":"%s"}\n' \
    "$host" "$1" "$2" "$(date -u +%FT%TZ)" "${3//\"/\'}" > "$state/$host.json.part" &&
    mv -f "$state/$host.json.part" "$state/$host.json"
}

reachable() { [[ "$host" == cell || "$host" == feed ]] || ssh -o BatchMode=yes -o ConnectTimeout=5 "$host" true 2>/dev/null; }

# Build on this host, in a clean env: build_linux [then-command].
build_linux() {
  # Cove's own toolchain (Rust 1.96) on a clean PATH: without it build-linux.sh
  # loads the stack's Rust, whose PKG_CONFIG_PATH hides the system GTK/atk the
  # webview links against ("you may need to install atk", 2026-10-18).
  local tc="${APP_RUST:-$HOME/.local/share/cove-rust}" i
  # This host is busy: the release profile's fat-LTO link wants 2+ GB in one
  # rustc, and earlyoom killed it at 2 GB free (2026-10-18). The laptop cannot
  # build it itself (no GTK/WebKit dev packages, Rust 1.88, no root), so: wait
  # for 8 GB, then thin LTO over 4 jobs - a desktop test build.
  # One build at a time: the cell's and the laptop's start on the same
  # release, and two fat links at once is the earlyoom kill above.
  exec 8> "$state/build.lock"; flock 8
  for i in $(seq 1 60); do
    (( $(awk '/MemAvailable/ {print int($2/1048576)}' /proc/meminfo) >= 8 )) && break
    sleep 30
  done
  ( cd "$app" && env -i WEBVIEW="${WEBVIEW:-1}" ARCH="${ARCH:-}" HOME="$HOME" USER="$USER" TMPDIR="$HOME/tmp" RUSTUP_HOME="$tc/rustup" CARGO_HOME="$tc/cargo" \
      CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_BUILD_JOBS=4 \
      PATH="$tc/cargo/bin:/usr/local/bin:/usr/bin:/bin" bash -c "nice -n 10 ./build-linux.sh${1:+ && $1}" ) >> "$state/$host.log" 2>&1
}

# The installer's download - repo.ndexr.io/ndexr/cove, what
# `curl … install.sh | sh` and the updater read on every new box (operator,
# 2026-11-26: "make sure that everything is updated through cvmfs and ndexr.io
# installer, everywhere"; a new server got 0.1.31 and its settings window, a
# day after the guided setup had replaced it). Every Linux arch, published
# when Cargo.toml's version is not on the feed yet: bumping the version is
# the whole of shipping to the installer.
# A version nobody moves is an update nobody gets: a desktop compares versions
# only, and 0.1.47 stood from 2026-11-30 to 2026-12-22 while 130 commits went
# to the browser alone. So when WHATSNEW.md has lines from after the feed's
# last release, and that release is a day old, this release is the next patch
# version. The save it makes is an ordinary one: run.sh builds it, and the
# feed lane it fires publishes it.
next_version_if_stale() {
  local v on at newest next
  v="$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$app/Cargo.toml" | head -1)"
  read -r on at < <(curl -fsS --max-time 15 "https://repo.ndexr.io/ndexr/cove/linux-x86_64/latest/release.json" 2>/dev/null |
    python3 -I -c 'import json,sys; r=json.load(sys.stdin); print(r["version"], r["published_at"][:16].replace("T"," "))' 2>/dev/null) || return 1
  [[ "$on" == "$v" && -n "$at" ]] || return 1
  (( $(date -u +%s) - $(date -u -d "$at" +%s) >= 86400 )) || return 1
  newest="$(sed -n 's/^- \(20[0-9-]*\)[ T]\([0-9:]*\)Z .*/\1 \2/p' "$app/WHATSNEW.md" | sort | tail -1)"
  [[ "$newest" > "$at" ]] || return 1
  next="${v%.*}.$(( ${v##*.} + 1 ))"
  python3 -I - "$app" "$v" "$next" <<'PY' || return 1
import os, re, sys
app, v, new = sys.argv[1:]
for name, pat in (("Cargo.lock", r'(name = "cove"\nversion = ")%s"'), ("Cargo.toml", r'(?m)^(version *= *")%s"')):
    p = os.path.join(app, name)
    text, n = re.subn(pat % re.escape(v), r'\g<1>%s"' % new, open(p).read(), count=1)
    if n != 1:
        sys.exit("no version %s in %s" % (v, name))
    with open(p + ".part", "w") as f:
        f.write(text)
    os.replace(p + ".part", p)
PY
  echo "$next"
}

feed() {
  # Every platform built here, each published when it is behind Cargo.toml's
  # version (operator, 2026-11-26: "github repo branch must always equal
  # current version of software for ALL platforms across NDEXR"). Windows was
  # left out until then and sat a version behind (0.1.31 beside 0.1.32).
  local v p on behind=()
  v="$(sed -n 's/^version *= *"\(.*\)"/\1/p' "$app/Cargo.toml" | head -1)"
  for p in linux-x86_64 linux-aarch64 windows-x86_64; do
    on="$(curl -fsS "https://repo.ndexr.io/ndexr/cove/$p/latest/release.json" 2>/dev/null | sed -n 's/.*"version":"\([^"]*\)".*/\1/p')"
    [[ "$on" == "$v" ]] || behind+=("$p")
  done
  if [[ ${#behind[@]} -eq 0 ]]; then
    if on="$(next_version_if_stale)"; then echo "the feed has $v; moved to $on for what is new since, published by the release that makes"
    else echo "the feed has $v on every platform built here"; fi
    return 0
  fi
  for p in "${behind[@]}"; do
    case $p in
      linux-x86_64) build_linux || { echo "the x86_64 build of $v failed"; return 1; } ;;
      linux-aarch64) ARCH=aarch64 build_linux || { echo "the aarch64 build of $v failed"; return 1; } ;;
      windows-x86_64) build_windows || { echo "the Windows build of $v failed"; return 1; } ;;
    esac
  done
  # The builds hold the build lock on fd 8, and publish.sh takes it too.
  exec 8>&-
  ( cd "$app" && PATH="$HOME/.local/bin:$PATH" ./publish.sh "${behind[@]}" ) >> "$state/$host.log" 2>&1 || { echo "publishing $v failed"; return 1; }
  echo "published $v to the feed (${behind[*]})"
}

# Windows, cross-compiled here (build-windows.sh), on Cove's toolchain, which
# carries the x86_64-pc-windows-gnu target; under the same lock and memory
# wait as build_linux.
build_windows() {
  local tc="${APP_RUST:-$HOME/.local/share/cove-rust}" i
  exec 8> "$state/build.lock"; flock 8
  for i in $(seq 1 60); do
    (( $(awk '/MemAvailable/ {print int($2/1048576)}' /proc/meminfo) >= 8 )) && break
    sleep 30
  done
  ( cd "$app" && env -i HOME="$HOME" USER="$USER" TMPDIR="$HOME/tmp" RUSTUP_HOME="$tc/rustup" CARGO_HOME="$tc/cargo" \
      CARGO_PROFILE_RELEASE_LTO=thin CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16 CARGO_BUILD_JOBS=4 \
      PATH="$tc/cargo/bin:/usr/local/bin:/usr/bin:/bin" bash -c "nice -n 10 ./build-windows.sh" ) >> "$state/$host.log" 2>&1
}

cell() {
  WEBVIEW=0 build_linux || { echo "the cell build failed"; return 1; }
  echo "built app/dist-cell/linux-x86_64/cove.tar.gz; cells take it within a minute, running ones at their next start"
}

laptop() {
  local arch=x86_64 tgz
  build_linux || { echo "the Linux build failed"; return 1; }
  tgz="$app/dist/linux-$arch/cove.tar.gz"
  ssh "$host" 'mkdir -p ~/.cache/cove-desktop' &&
    scp -q "$tgz" "$host:.cache/cove-desktop/cove.tar.gz" || { echo "copy to the laptop failed"; return 1; }
  # shellcheck disable=SC2016
  ssh "$host" 'bash -s' >> "$state/$host.log" 2>&1 <<'SH' || { echo "install on the laptop failed"; return 1; }
set -e
cd ~/.cache/cove-desktop && rm -rf cove-*-linux-* && tar xzf cove.tar.gz
./cove-*-linux-*/install.sh
SH
  # Installed is not the same as able to start: say what it lacks.
  local missing
  missing="$(ssh "$host" 'b=$(command -v cove || echo ~/.local/bin/cove); ldd "$b" 2>/dev/null | awk "/not found/ {print \$1}" | tr "\n" " "')"
  if [[ -n "$missing" ]]; then
    echo "installed, but it cannot start until the laptop has: $missing- install WebKitGTK 4.1 there once (Gentoo: net-libs/webkit-gtk:4.1; Debian/Ubuntu: libwebkit2gtk-4.1-0)"
    return 2
  fi
  echo "installed in ~/.local/bin/cove"
}

neo() {
  # Universal (Apple silicon and Intel): this dist/darwin is also what
  # publish.sh ships to the download page, and an arm64-only one went there
  # once a push built after a universal one (2026-11-02).
  NEO_APP=cove.ndexr.io NEO_HOST="$host" \
    nice -n 10 "$domains/neo.svbt.ndexr.io/neo/build-desktop.sh" --install >> "$state/$host.log" 2>&1 ||
    { echo "the macOS build or install failed"; return 1; }
  echo "installed /Applications/Cove.app"
}

run_one() {
  host="$1"
  [[ -n "${2:-}" ]] && echo "$2" > "$state/$host.want"
  [[ -f "$state/$host.want" ]] || echo "by-hand-$(date -u +%Y%m%dT%H%M%SZ)" > "$state/$host.want"
  exec 9> "$state/$host.lock"
  flock -n 9 || exit 0          # a runner is going; it picks up the newer want
  while :; do
    sleep "$SETTLE"             # let a burst of saves settle into one build
    local want done note rc
    want="$(cat "$state/$host.want")"
    done="$(cat "$state/$host.done" 2>/dev/null || true)"
    [[ "$want" == "$done" ]] && break
    if ! reachable; then
      log "skip $want: $host does not answer"
      mark "$done" "unreachable" "$host did not answer for $want; the next release tries again"
      break
    fi
    log "build $want"
    mark "$done" "building" "building $want"
    note="$("$host")"; rc=$?
    log "rc=$rc $note"
    case $rc in
      0) echo "$want" > "$state/$host.done"; mark "$want" "ok" "$note" ;;
      2) echo "$want" > "$state/$host.done"; mark "$want" "needs-action" "$note" ;;
      *) mark "$done" "failed" "$want: $note - see $state/$host.log"; break ;;
    esac
    # Keep the log to its last 4000 lines.
    tail -n 4000 "$state/$host.log" > "$state/$host.log.part" && mv -f "$state/$host.log.part" "$state/$host.log"
  done
}

case "${1:-}" in
  status) status ;;
  laptop|neo|cell|feed) SETTLE="${SETTLE_ONE:-0}" run_one "$1" "${2:-}" ;;
  all)
    # Each in a transient unit of its own: started from run.sh, a plain child
    # would die with cove-onprem on its next restart, mid-build.
    # Not the laptop (operator, 2026-11-20: "you cant touch the laptop outside
    # of me updating it"): it takes each release from the published feed
    # (src/host/update.rs), like anyone's. `desktop-push.sh laptop` by hand still works.
    for h in neo cell feed; do
      systemd-run --user --quiet --collect --unit="cove-desktop-$h-$(date +%s%N)" \
        --setenv=SETTLE="$SETTLE" "$0" "$h-queued" "${2:-}" 2>/dev/null ||
        setsid "$0" "$h-queued" "${2:-}" < /dev/null > /dev/null 2>&1 &
    done ;;
  laptop-queued|neo-queued|cell-queued|feed-queued) run_one "${1%-queued}" "${2:-}" ;;
  *) echo "usage: desktop-push.sh all <release> | laptop|neo|cell|feed [release] | status" >&2; exit 2 ;;
esac

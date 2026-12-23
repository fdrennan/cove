#!/usr/bin/env bash
# Build the UI for the browser — what `cove serve` hands out — into
# dist/web/: index.html, cove.js, cove_bg.wasm, icon.svg.
#
#   ./build-web.sh
#
# Needs: rustup's wasm32-unknown-unknown target, and wasm-bindgen-cli at the
# exact version Cargo.lock pins (checked below). wasm-opt is used if present.
# The bundle is the same on every OS and arch: build it once (neo does, in
# neo.svbt.ndexr.io/neo/build-desktop.sh) and ship it in every package.
set -euo pipefail

here="$(cd "$(dirname "$0")" && pwd)"
out="$here/dist/web"
want="$(awk '/^name = "wasm-bindgen"$/{getline; gsub(/version = |"/,""); print; exit}' "$here/Cargo.lock")"
have="$(wasm-bindgen --version 2>/dev/null | awk '{print $2}')"
[[ "$have" == "$want" ]] || { echo "need wasm-bindgen-cli $want (have: ${have:-none}): cargo install wasm-bindgen-cli --version $want --locked" >&2; exit 1; }
rustup target add wasm32-unknown-unknown >/dev/null

echo "▸ building the UI for wasm32"
cargo build --profile web --target wasm32-unknown-unknown --manifest-path "$here/Cargo.toml"
# The last build's module, to tell whether this one is the same bytes (below).
last="$here/target/last-web"
rm -rf "$last"
[[ -d "$out" ]] && mv "$out" "$last"
mkdir -p "$out"
wasm-bindgen --target web --no-typescript --out-dir "$out" \
  "$here/target/wasm32-unknown-unknown/web/cove.wasm"
if command -v wasm-opt >/dev/null; then
  wasm-opt -O3 -o "$out/cove_bg.wasm" "$out/cove_bg.wasm"
fi
# THE DOWNLOAD (2026-12-23: 7.0 MB of on-the-fly gzip took 65 s over a busy
# line, and three of five releases sent the same bytes again under a new
# address). server.rs names cove_bg.wasm by its time, so a module that did not
# change keeps its time and a browser keeps its copy; and a brotli copy lies
# beside it, a third smaller, which the page asks for on a secure one.
wasm="$out/cove_bg.wasm"
brotli="$(command -v brotli || echo /opt/ndexr/stack/x86_64-pc-linux-gnu/prefix/x86_64-pc-linux-gnu/bin/brotli)"
if cmp -s "$wasm" "$last/cove_bg.wasm"; then
  touch -r "$last/cove_bg.wasm" "$wasm"
  [[ -f "$last/cove_bg.wasm.br" ]] && cp -p "$last/cove_bg.wasm.br" "$out/"
fi
if [[ ! -f "$wasm.br" && -x "$brotli" ]]; then
  "$brotli" -q "${COVE_BROTLI_Q:-9}" --lgwin=24 -c "$wasm" >"$wasm.br.part" && mv "$wasm.br.part" "$wasm.br" || rm -f "$wasm.br.part"
fi
rm -rf "$last"
cp "$here/web/index.html" "$out/"
# The headset's 3D space: only a headset asks for it. space.js and three.js
# are named by time (server.rs, below) because scripts are kept for a year.
cp -rp "$here/web/space" "$out/"
rm -f "$out/space/"*.test.mjs
sed -i "s#\./vendor/three\.js#./vendor/three.js?v=$(cksum <"$here/web/space/vendor/three.js" | cut -d' ' -f1)#" "$out/space/space.js"
cp "$here/packaging/linux/io.ndexr.cove.svg" "$out/icon.svg"
# A web app on a phone's Home Screen opens full screen: its manifest and icon.
cp "$here/web/manifest.webmanifest" "$out/"
cp "$here/packaging/macos/cove-icon-1024.png" "$out/icon.png"
# The picture a link to Cove shows when shared (index.html og:image), 1200x630.
cp "$here/web/og.png" "$out/og.png"
# The loading page's photograph - the one backdrop.rs paints behind the app.
cp "$here/assets/backdrops/star-trails-1920.webp" "$out/splash.webp"
echo "✓ $out ($(du -sh "$out" | cut -f1))"

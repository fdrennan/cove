#!/usr/bin/env bash
# Publish the source of the Cove that publish.sh just shipped, for the stack's
# `ml cove`: `ndexr stack up` builds this one when it is newer than the copy
# packed into the ndexr binary, so the module follows Cove's releases and not
# ndexr's (referral #832).
#
#   ./publish-source.sh [--dry-run]
#
# Layout, beside the platforms: source/<version>/cove-src.tar.gz (kept),
# source/latest/{cove-src.tar.gz,source.json}. The pointer is not named
# release.json, or publish.sh's manifest would list "source" as a platform.
#
# The commit's app/ plus the built browser UI (dist/web, gitignored), under
# cove-<version>/ - what ndexr's build.rs packs. From the commit, never the
# working tree: other sessions edit it.
set -euo pipefail
here="$(cd "$(dirname "$0")" && pwd)"; cd "$here"
bucket="${NDEXR_DIST_BUCKET:-s3://ndexr/ndexr/cove}"
public="${NDEXR_DIST_URL:-https://repo.ndexr.io/ndexr/cove}"
dry=""; [[ "${1:-}" == --dry-run ]] && dry="--dryrun"
commit="$(git rev-parse HEAD)"
version="$(git show "$commit:./Cargo.toml" | sed -n 's/^version *= *"\(.*\)"/\1/p' | head -1)"
[[ -n "$version" ]] || { echo "no version in Cargo.toml at $commit" >&2; exit 1; }
[[ -f dist/web/index.html && -f dist/web/cove_bg.wasm ]] || { echo "no dist/web - build the browser UI first" >&2; exit 1; }

w="$(mktemp -d "${TMPDIR:-/tmp}/cove-src.XXXXXX")"; trap 'rm -rf "${w:?}"' EXIT
top="cove-$version"
mkdir "$w/$top"
# From the repository's top: run in app/, git archive looks for app/ inside the tree it is given, finds nothing and
# says nothing. 0.1.48 and 0.1.51 went out as the browser UI alone, and the stack could not build Cove (2026-12-24).
git -C "$(git rev-parse --show-toplevel)" archive "$commit:$(git rev-parse --show-prefix)" | tar -x -C "$w/$top"
[[ -f "$w/$top/Cargo.toml" && -f "$w/$top/src/main.rs" ]] || { echo "the packed source has no code in it" >&2; exit 1; }
rm -rf "${w:?}/$top/dist"; mkdir "$w/$top/dist"; cp -r dist/web "$w/$top/dist/web"
tar -C "$w" --sort=name --owner=0 --group=0 --numeric-owner --mtime="@$(git show -s --format=%ct "$commit")" -cf - "$top" | gzip -9n > "$w/cove-src.tar.gz"
sum="$(sha256sum "$w/cove-src.tar.gz" | cut -d' ' -f1)"; n="$(stat -c %s "$w/cove-src.tar.gz")"
printf '{"version":"%s","commit":"%s","file":"cove-src.tar.gz","sha256":"%s","bytes":%s,"url":"%s/source/%s/cove-src.tar.gz"}\n' \
  "$version" "$commit" "$sum" "$n" "$public" "$version" > "$w/source.json"

# One version, one source: the module's checksum comes from here.
old="$(aws s3 cp "$bucket/source/$version/source.json" - 2>/dev/null || true)"
if [[ -n "$old" ]]; then
  [[ "$old" == *"\"commit\":\"$commit\""* ]] || echo "source $version is already published from another commit; left as it is"
  exit 0
fi
put() { aws s3 cp $dry --only-show-errors "$@"; }
put "$w/cove-src.tar.gz" "$bucket/source/$version/cove-src.tar.gz"
put "$w/source.json" "$bucket/source/$version/source.json" --content-type application/json
put "$w/cove-src.tar.gz" "$bucket/source/latest/cove-src.tar.gz"
put "$w/source.json" "$bucket/source/latest/source.json" --content-type application/json --cache-control no-cache
cat "$w/source.json"

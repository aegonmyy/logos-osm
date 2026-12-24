#!/usr/bin/env bash
# check-vendored-core.sh — fail if a shipped vendored Rust core is
# missing or predates the current registry account schema.
#
# The .lgx packages do not compile the Rust core: flake.nix stages the
# pre-built binaries committed under module/vendor/<system>/ (the
# external_libraries + vendor_path mechanism in module/metadata.json).
# When the SDK moved to the LEZ v0.4 actor model, those binaries were
# not rebuilt, so catalog 1.8.0 shipped a pre-v0.4 core that failed
# every registry read with: unknown field actor_states, expected shards.
# The linux-arm64 variant shipped no core at all (no aarch64-linux
# vendor directory). This check makes both failures loud.
#
# Checks, for every variant the catalog publishes:
#   1. the vendored core file exists;
#   2. it contains the v0.4 account-schema marker (actor_states), which
#      a core built from current source embeds via the LEZ account
#      types and a pre-v0.4 core does not;
#   3. in a git checkout, the vendored core was committed no earlier
#      than the last osm-sdk/src change, so an SDK change without a
#      core rebuild cannot ship silently.
#
# windows-x86_64 is excluded: that catalog variant is dropped (mingw
# cross build hangs), and module/vendor/x86_64-windows/logos_osm.dll
# is still the pre-v0.4 build. Rebuilding it is required before the
# windows variant is re-added; add it back to CORES then.
#
# Usage: scripts/check-vendored-core.sh [repo-root]
set -euo pipefail
ROOT="${1:-$(cd "$(dirname "$0")/.." && pwd)}"
MARKER="actor_states"
CORES=(
  "module/vendor/x86_64-linux/liblogos_osm.so"
  "module/vendor/aarch64-linux/liblogos_osm.so"
  "module/vendor/aarch64-darwin/liblogos_osm.dylib"
)
fail=0
for core in "${CORES[@]}"; do
  path="$ROOT/$core"
  if [ ! -f "$path" ]; then
    echo "::error::vendored core missing: $core (its catalog variant would ship without a Rust core)"
    fail=1
    continue
  fi
  if ! grep -a -q "$MARKER" "$path"; then
    echo "::error::vendored core predates the v0.4 account schema (no $MARKER): $core — rebuild it from current source before releasing"
    fail=1
  else
    echo "ok: $core contains $MARKER"
  fi
done
if git -C "$ROOT" rev-parse --git-dir >/dev/null 2>&1; then
  sdk_ts=$(git -C "$ROOT" log -1 --format=%ct -- osm-sdk/src || echo 0)
  for core in "${CORES[@]}"; do
    core_ts=$(git -C "$ROOT" log -1 --format=%ct -- "$core" || echo 0)
    if [ "${core_ts:-0}" -lt "${sdk_ts:-0}" ]; then
      echo "::error::vendored core $core was committed before the last osm-sdk/src change — rebuild it from current source before releasing"
      fail=1
    fi
  done
fi
exit $fail

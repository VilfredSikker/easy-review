#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export CARGO_TARGET_DIR="$ROOT/target/tui"
"$ROOT/scripts/cargo-gc.sh" --quiet

# ADR 0146
export CARGO_PROFILE_RELEASE_LTO="${CARGO_PROFILE_RELEASE_LTO:-thin}"

if [ "${1:-}" = "test" ]; then
  shift
  exec "$ROOT/scripts/rust-tests.sh" "$@"
fi
exec cargo "$@"

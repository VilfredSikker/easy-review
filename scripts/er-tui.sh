#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
export CARGO_TARGET_DIR="$ROOT/target/tui"
"$ROOT/scripts/cargo-gc.sh" --quiet
exec cargo "$@"

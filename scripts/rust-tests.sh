#!/usr/bin/env bash
# ADR 0146
set -euo pipefail
cd "$(dirname "$0")/.."

if ! cargo nextest --version >/dev/null 2>&1; then
  if [ -n "${CI:-}" ]; then
    echo "rust-tests: cargo-nextest is missing" >&2
    exit 1
  fi
  echo "rust-tests: cargo-nextest is not installed, so this takes several times longer." >&2
  echo "rust-tests: run \`just install-deps\` to install it." >&2
  exec cargo test "$@"
fi

[ "$#" -gt 0 ] || set -- --workspace
cargo nextest run "$@"

docs=()
has_docs=0
while [ "$#" -gt 0 ]; do
  case "$1" in
    --workspace) has_docs=1; docs=(--workspace); shift ;;
    -p)
      if [ "$2" != "er-tui" ]; then has_docs=1; docs+=(-p "$2"); fi
      shift 2 ;;
    *) exit 0 ;;
  esac
done
if [ "$has_docs" = 1 ]; then
  cargo test -q --doc "${docs[@]}"
fi

#!/usr/bin/env bash

set -euo pipefail

BASE="$1"
shift

if ! git rev-parse --verify "$BASE" >/dev/null 2>&1; then
  echo "error: invalid base branch '$BASE'" >&2
  exit 1
fi
echo "ok"

mkdir -p .er
git diff "$BASE" --unified=3 --no-color --no-ext-diff "$@" > .er/diff-tmp
shasum -a 256 .er/diff-tmp

git rev-parse --short HEAD

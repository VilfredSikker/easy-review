#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

if [ -z "${ER_PLAYWRIGHT_FROM:-}" ] && [ ! -d "$root/desktop-ui/node_modules/playwright" ]; then
  (cd "$root/desktop-ui" && bun install --frozen-lockfile)
fi

cd "$root"
if [ "$#" -gt 0 ]; then
  exec node --test "$@"
fi
exec node --test tools/er-arch-map/test/*.test.mjs

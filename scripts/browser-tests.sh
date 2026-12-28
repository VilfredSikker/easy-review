#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root/desktop-ui"

if [ ! -d node_modules/playwright ]; then
  bun install --frozen-lockfile
fi

bunx playwright install chromium-headless-shell

if [ "${1:-}" = "--install-only" ]; then
  exit 0
fi

exec bun test browser-tests "$@"

#!/usr/bin/env bash
set -euo pipefail

plugin_root="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
# shellcheck source=lib/json-field.sh
source "$plugin_root/lib/json-field.sh"
# shellcheck source=lib/open-review-pane.sh
source "$plugin_root/lib/open-review-pane.sh"

url="${HERDR_PLUGIN_CLICKED_URL:-}"
if [[ -z "$url" ]]; then
  echo "missing HERDR_PLUGIN_CLICKED_URL" >&2
  exit 0
fi

open_review_pane --focus --env "HERDR_PLUGIN_CLICKED_URL=${url}"
exit 0

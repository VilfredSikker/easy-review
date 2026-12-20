#!/usr/bin/env bash
set -uo pipefail

usage() {
  echo "usage: run-er.sh review|post <pr>" >&2
  echo "  env: ER (the er binary), ER_BASE (optional), ER_FAIL_ON_IMPORTANT (true|false)" >&2
  exit 2
}

[ "$#" -eq 2 ] || usage
mode="$1"
pr="$2"
er="${ER:-er}"

case "$pr" in
  '' | *[!0-9]*) echo "::error::the pull request number must be a number, got '$pr'" >&2; exit 2 ;;
esac

args=(review --pr "$pr")
case "$mode" in
  review)
    if [ -n "${ER_BASE:-}" ]; then
      args+=(--base "$ER_BASE")
    fi
    ;;
  post) args+=(--post) ;;
  *) usage ;;
esac

out="$(mktemp)"
trap 'rm -f "$out"' EXIT
"$er" "${args[@]}" | tee "$out"
code="${PIPESTATUS[0]}"

if [ -n "${GITHUB_STEP_SUMMARY:-}" ]; then
  {
    echo "### er review ($mode), exit $code"
    echo
    echo '```'
    cat "$out"
    echo '```'
  } >>"$GITHUB_STEP_SUMMARY"
fi

case "$code" in
  0) exit 0 ;;
  1)
    if [ "$mode" = post ] && [ "${ER_FAIL_ON_IMPORTANT:-false}" = true ]; then
      echo "::error::the review found Important Confirmed findings"
      exit 1
    fi
    exit 0
    ;;
  *) exit "$code" ;;
esac

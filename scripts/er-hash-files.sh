#!/usr/bin/env bash

set -euo pipefail

mkdir -p .er
git diff "$@" > .er/diff-tmp

current_file=""
current_section=""

while IFS= read -r line; do
  if [[ "$line" == "diff --git a/"* ]]; then
    if [[ -n "$current_file" ]]; then
      hash=$(printf '%s' "$current_section" | shasum -a 256 | cut -d' ' -f1)
      printf "%s\t%s  .er/diff-tmp\n" "$current_file" "$hash"
    fi
    current_file="${line#diff --git a/}"
    current_file="${current_file%% b/*}"
    current_section="$line"$'\n'
  else
    current_section+="$line"$'\n'
  fi
done < .er/diff-tmp

if [[ -n "$current_file" ]]; then
  hash=$(printf '%s' "$current_section" | shasum -a 256 | cut -d' ' -f1)
  printf "%s\t%s  .er/diff-tmp\n" "$current_file" "$hash"
fi

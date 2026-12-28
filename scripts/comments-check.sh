#!/usr/bin/env bash
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

# ADR 0076
PATTERNS='review-fix-loop|§[A-Z][0-9]+|plan O[0-9]|first-paint plan|release/v[0-9]|the merge commit|\([OJCRSBF][0-9][):,]|P[0-9]-[0-9]|\bP[0-2][0-9]\b|Step [A-Z][0-9]:|Part [A-Z]:|issues? #[0-9]+'
PATTERNS="$PATTERNS"'|flag path|flag-o(n|ff)\b|\b[Tt]he App\b|\bApp (lock|mutex)\b'

echo "comments-check: scanning inline comments"
echo

report=""
while IFS= read -r file; do
  [ -n "$file" ] || continue
  case "$file" in
    *.sh) prefix='^[[:space:]]*#' ;;
    *)    prefix='^[[:space:]]*(//|///|//!|/\*|\*)' ;;
  esac
  found="$(grep -nE "$prefix" "$file" 2>/dev/null | grep -E "$PATTERNS" 2>/dev/null \
             | sed "s|^|$file:|" || true)"
  [ -n "$found" ] || continue
  report="${report}${found}
"
done < <(find crates desktop-ui/src scripts -type f \
           \( -name '*.rs' -o -name '*.ts' -o -name '*.svelte' \
              -o -name '*.css' -o -name '*.sh' \) \
           -not -path '*/node_modules/*' -not -path '*/target/*' \
           -not -path '*/dist/*' \
           -not -name 'comments-check.sh' 2>/dev/null | sort)

if [ -z "$report" ]; then
  echo "  no unresolvable citations in inline comments"
  echo
  echo "comments-check: ok"
  exit 0
fi

count=0
while IFS= read -r line; do
  [ -n "$line" ] || continue
  count=$((count + 1))
  printf '  %s\n' "$line"
done <<EOF
$report
EOF

echo
echo "comments-check: FAILED — $count comment(s) cite something a reader cannot resolve."
echo "See docs/agents/writing-docs.md, 'Inline comments'. State the constraint, or"
echo "drop the reference and put the reasoning in an ADR."
exit 1

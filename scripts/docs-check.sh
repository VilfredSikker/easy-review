#!/usr/bin/env bash
set -eu

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

DOCS="
CLAUDE.md
AGENTS.md
CONTEXT.md
docs/agents/domain.md
docs/agents/issue-tracker.md
docs/agents/triage-labels.md
docs/agents/writing-docs.md
docs/config-reference.md
docs/DEVELOPMENT.md
docs/quality-checks.md
crates/er-git/CLAUDE.md
crates/er-github/CLAUDE.md
crates/er-store/CLAUDE.md
crates/er-service/src/watch/CLAUDE.md
crates/er-tui/src/ui/CLAUDE.md
crates/er-desktop/agent.md
desktop-ui/agent.md
desktop-ui/src/lib/stores/agent.md
desktop-ui/src/lib/components/agent.md
"
DOCS="$DOCS ${DOCS_EXTRA:-}"

ILLUSTRATIVE="config.rs er-api compute_poll_revision ExportModal.svelte er_storage.rs index.ts data.js buffer_memory.rs bunfig.toml"

fail=0
note() { printf '  %s\n' "$1"; fail=1; }
is_illustrative() {
  for x in $ILLUSTRATIVE; do [ "$1" = "$x" ] && return 0; done
  return 1
}

echo "docs-check: scanning agent-facing docs"
echo

RUNTIME_ARTIFACTS="config.toml agents.toml review.json questions.json notes.json order.json checklist.json github-comments.json session.json tour.json triage.json professor.json summary.md reviewed.json"
is_runtime() {
  for x in $RUNTIME_ARTIFACTS; do [ "$1" = "$x" ] && return 0; done
  return 1
}

adrs_in_force() {
  local f
  for f in docs/adr/[0-9][0-9][0-9][0-9]-*.md; do
    grep -qE '^_Superseded by ADRs? 0[0-9]{3}[.,]' "$f" || printf '%s\n' "$f"
  done
}

echo "Citations:"
cited=0
for doc in $DOCS $(adrs_in_force); do
  [ -f "$doc" ] || { note "MISSING DOC: $doc"; continue; }
  ddir="$(dirname "$doc")"
  bases="$ddir ."
  case "$doc" in
    crates/*/src/*) bases="$ddir crates/$(echo "$doc" | cut -d/ -f2)/src ." ;;
  esac

  while IFS= read -r cit; do
    [ -n "$cit" ] || continue
    is_illustrative "$cit" && continue
    is_runtime "$cit" && continue
    cited=$((cited + 1))

    case "$cit" in
      */*)
        ok=0
        for b in $bases; do
          [ -e "$b/$cit" ] && { ok=1; break; }
        done
        [ "$ok" -eq 1 ] || note "$doc cites '$cit' — does not resolve"
        ;;
      *)
        git ls-files --cached --others --exclude-standard -- "$cit" "*/$cit" | grep -q . \
          || note "$doc cites '$cit' — no file with that name anywhere"
        ;;
    esac
  done < <(grep -oE '`[A-Za-z0-9_][A-Za-z0-9_/.-]*\.(rs|ts|svelte|toml|sh|js|css)`' "$doc" 2>/dev/null \
             | tr -d '`' | sort -u)
done
echo "  $cited citations checked"
echo

echo "Links:"
links=0
for doc in $DOCS; do
  [ -f "$doc" ] || continue
  dir="$(dirname "$doc")"
  while IFS= read -r link; do
    [ -n "$link" ] || continue
    case "$link" in
      http*|\#*) continue ;;
      /*) target=".$link" ;;
      *)  target="$dir/$link" ;;
    esac
    links=$((links + 1))
    [ -e "$target" ] || note "$doc links to '$link' — does not resolve"
  done < <(grep -oE '\]\([^)#]+\)' "$doc" 2>/dev/null | sed 's/](//;s/)$//' | sort -u)
done
echo "  $links links checked"
echo

echo "ADR references:"
refs=0
for doc in $DOCS docs/adr/*.md; do
  [ -f "$doc" ] || continue
  while IFS= read -r n; do
    [ -n "$n" ] || continue
    refs=$((refs + 1))
    find docs/adr -name "$n-*" 2>/dev/null | grep -q . || note "$doc references ADR $n — no such ADR"
  done < <(grep -oE '(ADR|adr/)[- ]?0[0-9]{3}' "$doc" 2>/dev/null | grep -oE '0[0-9]{3}' | sort -u)
done
echo "  $refs ADR references checked"
echo

echo "User-facing links:"
ulinks=0
for page in docs/index.html docs/guide/*.html README.md ${HTML_EXTRA:-}; do
  [ -f "$page" ] || continue
  pdir="$(dirname "$page")"
  while IFS= read -r link; do
    [ -n "$link" ] || continue
    case "$link" in
      http*|mailto:*|\#*|data:*) continue ;;
    esac
    target="${link%%#*}"
    [ -n "$target" ] || continue
    ulinks=$((ulinks + 1))
    [ -e "$pdir/$target" ] || note "$page links to '$link' — does not resolve"
  done < <(grep -oE '(href|src)="[^"]+"' "$page" 2>/dev/null | sed 's/^[a-z]*="//;s/"$//' | sort -u)
done
echo "  $ulinks user-facing links checked"
echo

echo "Guide navigation:"
nave=0
if [ -f docs/guide/assets/docs.js ]; then
  while IFS= read -r f; do
    [ -n "$f" ] || continue
    nave=$((nave + 1))
    [ -f "docs/guide/$f" ] || note "docs/guide/assets/docs.js NAV lists '$f' — no such page"
  done < <(grep -oE "file: *'[a-zA-Z0-9_.-]+\.html'" docs/guide/assets/docs.js | sed "s/.*'\(.*\)'/\1/" | sort -u)
fi
echo "  $nave navigation entries checked"
echo

echo "Doc shape:"
shapes=0
for doc in $DOCS; do
  [ -f "$doc" ] || continue
  case "$doc" in
    *CLAUDE.md | *agent.md | CONTEXT.md) ;;
    *) continue ;;
  esac
  while IFS= read -r line; do
    [ -n "$line" ] || continue
    shapes=$((shapes + 1))
    note "$doc has an inventory table — restating the tree, which rots: $line"
  done < <(grep -nE '^\| *(File|Module|Key file|Key type|Type|Field|Struct) ' "$doc" 2>/dev/null)
  while IFS= read -r h; do
    [ -n "$h" ] || continue
    shapes=$((shapes + 1))
    note "$doc has an inventory heading: $h"
  done < <(grep -nE '^#{2,3} +(Files|Module Map|Type Reference|Structs|Key Types)$' "$doc" 2>/dev/null)
done
[ "$shapes" -eq 0 ] && echo "  no inventory shapes (the rot pattern) found"
echo

supersession_problems() {
  local dir="$1" f n
  local marks lists
  marks="$(mktemp)"
  lists="$(mktemp)"
  for f in "$dir"/[0-9][0-9][0-9][0-9]-*.md; do
    [ -f "$f" ] || continue
    n="$(basename "$f" | cut -c1-4)"
    grep -m1 -oE '^_Superseded by ADRs? 0[0-9]{3}' "$f" | grep -oE '0[0-9]{3}$' \
      | sed "s/^/$n /" >>"$marks"
    awk '/^_Supersedes /{on=1} on{print} on&&/_$/{exit}' "$f" | grep -oE '0[0-9]{3}' \
      | sed "s/$/ $n/" >>"$lists"
  done
  sort -u -o "$marks" "$marks"
  sort -u -o "$lists" "$lists"
  comm -23 "$marks" "$lists" | while read -r old new; do
    echo "ADR $old is marked superseded by ADR $new, but ADR $new's supersedes line does not list it"
  done
  comm -13 "$marks" "$lists" | while read -r old new; do
    echo "ADR $new's supersedes line lists ADR $old, but ADR $old has no 'Superseded by ADR $new' mark"
  done
  rm -f "$marks" "$lists"
}

supersession_self_test() {
  local t rc=0
  t="$(mktemp -d)"
  mkdir "$t/agree" "$t/unlisted" "$t/unmarked"
  printf '# a\n\n_Superseded by ADR 0002._\n' >"$t/agree/0001-a.md"
  printf '# b\n\n_Supersedes ADRs 0001 and\n0003._\n' >"$t/agree/0002-b.md"
  printf '# c\n\n_Superseded by ADR 0002 for one case._\n' >"$t/agree/0003-c.md"
  cp "$t/agree/"* "$t/unlisted/"
  cp "$t/agree/"* "$t/unmarked/"
  printf '# b\n\n_Supersedes ADR 0003._\n' >"$t/unlisted/0002-b.md"
  printf '# c\n' >"$t/unmarked/0003-c.md"
  [ -z "$(supersession_problems "$t/agree")" ] || rc=1
  supersession_problems "$t/unlisted" | grep -q "ADR 0001 is marked superseded by ADR 0002" || rc=1
  supersession_problems "$t/unmarked" | grep -q "lists ADR 0003, but ADR 0003 has no" || rc=1
  rm -rf "$t"
  return "$rc"
}

echo "Supersession:"
supersession_self_test || note "the supersession check missed a planted disagreement in its self-test"
sups=0
while IFS= read -r p; do
  [ -n "$p" ] || continue
  sups=$((sups + 1))
  note "$p"
done < <(supersession_problems docs/adr)
[ "$sups" -eq 0 ] && echo "  every superseded mark matches its superseding ADR's list"
echo

amendment_problems() {
  local dir="$1" f n
  local marks lists
  marks="$(mktemp "${TMPDIR:-/tmp}/docs-check.XXXXXX")"
  lists="$(mktemp "${TMPDIR:-/tmp}/docs-check.XXXXXX")"
  for f in "$dir"/[0-9][0-9][0-9][0-9]-*.md; do
    [ -f "$f" ] || continue
    n="$(basename "$f" | cut -c1-4)"
    grep -oE '^_Amended by ADR 0[0-9]{3}' "$f" | grep -oE '0[0-9]{3}$' \
      | sed "s/^/$n /" >>"$marks"
    awk '/^_Amends /{on=1} on{print} on&&/_$/{exit}' "$f" | grep -oE '0[0-9]{3}' \
      | sed "s/$/ $n/" >>"$lists"
  done
  sort -u -o "$marks" "$marks"
  sort -u -o "$lists" "$lists"
  comm -23 "$marks" "$lists" | while read -r old new; do
    echo "ADR $old is marked amended by ADR $new, but ADR $new's amends line does not list it"
  done
  comm -13 "$marks" "$lists" | while read -r old new; do
    echo "ADR $new's amends line lists ADR $old, but ADR $old has no 'Amended by ADR $new' mark"
  done
  rm -f "$marks" "$lists"
}

amendment_self_test() {
  local t rc=0
  t="$(mktemp -d "${TMPDIR:-/tmp}/docs-check.XXXXXX")"
  mkdir "$t/agree" "$t/unlisted" "$t/unmarked"
  printf '# a\n\n_Amended by ADR 0002: one rule changed._\n' >"$t/agree/0001-a.md"
  printf '# b\n\n_Amends ADRs 0001 and\n0003._\n' >"$t/agree/0002-b.md"
  printf '# c\n\n_Amended by ADR 0002: another rule changed._\n' >"$t/agree/0003-c.md"
  cp "$t/agree/"* "$t/unlisted/"
  cp "$t/agree/"* "$t/unmarked/"
  printf '# b\n\n_Amends ADR 0003._\n' >"$t/unlisted/0002-b.md"
  printf '# c\n' >"$t/unmarked/0003-c.md"
  [ -z "$(amendment_problems "$t/agree")" ] || rc=1
  amendment_problems "$t/unlisted" | grep -q "ADR 0001 is marked amended by ADR 0002" || rc=1
  amendment_problems "$t/unmarked" | grep -q "lists ADR 0003, but ADR 0003 has no" || rc=1
  rm -rf "$t"
  return "$rc"
}

echo "Amendments:"
amendment_self_test || note "the amendment check missed a planted disagreement in its self-test"
amends=0
while IFS= read -r p; do
  [ -n "$p" ] || continue
  amends=$((amends + 1))
  note "$p"
done < <(amendment_problems docs/adr)
[ "$amends" -eq 0 ] && echo "  every amended mark matches its amending ADR's list"
echo

echo "ADR areas:"
known_areas="$(scripts/adr-index.sh --areas)"
area_bad=0
for f in docs/adr/[0-9][0-9][0-9][0-9]-*.md; do
  [ -f "$f" ] || continue
  count="$(grep -cE '^_Area: ' "$f" || true)"
  if [ "$count" -ne 1 ]; then
    area_bad=$((area_bad + 1))
    note "$f has $count Area lines; it needs exactly one"
    continue
  fi
  area="$(sed -n 's/^_Area: \(.*\)\._$/\1/p' "$f")"
  case " $known_areas " in
    *" $area "*) ;;
    *) area_bad=$((area_bad + 1)); note "$f has an unknown area '$area'; known: $known_areas" ;;
  esac
done
[ "$area_bad" -eq 0 ] && echo "  every ADR has one known area"
echo

echo "ADR citations in code:"
code_refs=0
while IFS= read -r hit; do
  [ -n "$hit" ] || continue
  code_refs=$((code_refs + 1))
  n="$(printf '%s' "$hit" | grep -oE '[0-9]{4}$')"
  ls docs/adr/"$n"-*.md >/dev/null 2>&1 || note "${hit%%:*} cites ADR $n — no such ADR"
done < <(grep -rnoE 'ADR [0-9]{4}' crates desktop-ui/src scripts tools npm install.sh action.yml .github justfile Cargo.toml \
           --exclude-dir=node_modules --exclude-dir=target 2>/dev/null | sed -E 's/:[0-9]+:/:/' | sort -u)
echo "  $code_refs ADR citations in code checked"
echo

echo "ADR index:"
if scripts/adr-index.sh - | diff -u docs/adr/README.md - >/dev/null 2>&1; then
  echo "  docs/adr/README.md matches the ADR headers"
else
  note "docs/adr/README.md is stale; run scripts/adr-index.sh and commit the result"
fi
echo

if [ "$fail" -ne 0 ]; then
  echo "docs-check: FAILED — fix the citations above."
  echo "See docs/agents/writing-docs.md. A citation that no longer resolves is a"
  echo "doc bug: the sentence now asserts something untrue."
  exit 1
fi
echo "docs-check: ok"

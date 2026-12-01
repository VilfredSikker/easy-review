import type { FilterSuggestionSnapshot } from "./types";

const KIND_DRAFT = /^([+-]?)kind:([a-z]*)$/i;

export function visibleSuggestions(
  all: FilterSuggestionSnapshot[],
  draft: string,
): FilterSuggestionSnapshot[] {
  const trimmed = draft.trim();
  if (trimmed.length === 0) return all;
  const m = KIND_DRAFT.exec(trimmed);
  if (!m) return [];
  const [, sign, partial] = m;
  const typed = partial.toLowerCase();
  return all
    .filter((s) => s.kind === "kind" && s.name.startsWith(typed))
    .map((s) => ({ ...s, expr: `${sign}${s.expr}` }))
    .filter((s) => s.expr.toLowerCase() !== trimmed.toLowerCase());
}

export function moveHighlight(current: number, count: number, dir: 1 | -1): number {
  if (count === 0) return -1;
  if (current < 0) return dir === 1 ? 0 : count - 1;
  return (current + dir + count) % count;
}

export function suggestionLabel(s: Pick<FilterSuggestionSnapshot, "kind">): string {
  return s.kind === "history" ? "RECENT" : s.kind.toUpperCase();
}

export function suggestionFooter(shown: number, reviewed: number, total: number): string {
  return `${shown} ${shown === 1 ? "file" : "files"} · ${reviewed}/${total} reviewed`;
}

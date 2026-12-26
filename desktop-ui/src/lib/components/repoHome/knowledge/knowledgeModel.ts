import type { Freshness } from "$lib/protocol/generated/Freshness";
import type { Knowledge } from "$lib/protocol/generated/Knowledge";
import type { KnowledgePending } from "$lib/protocol/generated/KnowledgePending";
import type { KnowledgeRow } from "$lib/protocol/generated/KnowledgeRow";
import type { KnowledgeSource } from "$lib/protocol/generated/KnowledgeSource";
import type { FilterChip } from "$lib/components/ui/FilterChips.svelte";
import { timeAgo } from "$lib/time";

export type DocFilter = "all" | "out_of_date" | "aging" | "current";

export const DOC_FILTERS: readonly DocFilter[] = ["all", "out_of_date", "aging", "current"];

const FILTER_LABEL: Record<DocFilter, string> = {
  all: "All",
  out_of_date: "Out of date",
  aging: "Aging",
  current: "Current",
};

export const FRESHNESS_LABEL: Record<Freshness, string> = {
  current: "Current",
  aging: "Aging",
  out_of_date: "Out of date",
  unknown: "Unknown",
};

export const FRESHNESS_TONE: Record<Freshness, string> = {
  current: "text-success",
  aging: "text-warning",
  out_of_date: "text-error",
  unknown: "text-fg-3",
};

const SOURCE_LABEL: Record<KnowledgeSource, string> = {
  user: "You",
  setup: "Setup",
  agent: "Agent",
  map: "er Map",
  other: "Other",
};

export function parseDocFilter(value: string | undefined): DocFilter {
  return DOC_FILTERS.find((filter) => filter === value) ?? "all";
}

export function shownDocs(docs: readonly KnowledgeRow[], filter: DocFilter): KnowledgeRow[] {
  return docs.filter((doc) => filter === "all" || doc.freshness === filter);
}

export function filterChips(docs: readonly KnowledgeRow[]): FilterChip<DocFilter>[] {
  return DOC_FILTERS.map((value) => ({ value, label: FILTER_LABEL[value], count: shownDocs(docs, value).length }));
}

export function selectedDoc(docs: readonly KnowledgeRow[], id: string | undefined): KnowledgeRow | null {
  return docs.find((doc) => doc.id === id) ?? docs[0] ?? null;
}

export function routesText(routes: readonly string[]): string {
  return routes.length === 0 ? "(no routes)" : routes.join(", ");
}

export function parseRoutes(text: string): string[] {
  return text
    .split("\n")
    .map((line) => line.trim())
    .filter((line) => line !== "");
}

function plural(n: number, one: string): string {
  return `${n} ${one}${n === 1 ? "" : "s"}`;
}

export function changeText(doc: KnowledgeRow): string {
  if (doc.freshness === "unknown") return doc.unknownReason ?? "";
  const parts: string[] = [];
  if (doc.changedPct > 0) parts.push(`${doc.approximate ? "about " : ""}${doc.changedPct}% changed`);
  if (doc.newFiles.length > 0) parts.push(plural(doc.newFiles.length, "new file"));
  return parts.join(", ");
}

export function shortCommit(commit: string | null): string {
  return commit ? commit.slice(0, 7) : "";
}

export function stampText(doc: KnowledgeRow): string {
  const parts = [shortCommit(doc.commit), doc.checkedAt ? timeAgo(doc.checkedAt) : ""].filter(Boolean);
  return parts.join(" · ") || "Never checked";
}

export function byText(doc: KnowledgeRow): string {
  const by = SOURCE_LABEL[doc.source];
  return doc.edited && doc.source !== "user" ? `${by}, edited` : by;
}

export function writtenByLine(doc: KnowledgeRow): string {
  const by = doc.source === "user" ? "you" : SOURCE_LABEL[doc.source];
  return `Written by ${by}${doc.edited && doc.source !== "user" ? ", edited since" : ""}`;
}

export function needsAttention(doc: KnowledgeRow): boolean {
  return doc.freshness === "out_of_date" || doc.freshness === "aging";
}

export function pendingFor(knowledge: Knowledge, docId: string): KnowledgePending[] {
  return knowledge.pending.filter((item) => item.docId === docId);
}

export function proposedDocs(knowledge: Knowledge): KnowledgePending[] {
  return knowledge.pending.filter((item) => item.kind === "new_doc");
}

export function pendingSource(item: Pick<KnowledgePending, "pr" | "fromContributor">): string {
  const from = item.pr === null ? "A review" : `A review on PR #${item.pr}`;
  return item.fromContributor ? `${from} (a contributor's PR)` : from;
}

export interface DiffLine {
  kind: "same" | "add" | "del";
  text: string;
}

const MAX_DIFF_CELLS = 4_000_000;

function splitLines(text: string): string[] {
  const lines = text.split("\n");
  if (lines.at(-1) === "") lines.pop();
  return lines;
}

export function lineDiff(before: string, after: string): DiffLine[] {
  const a = splitLines(before);
  const b = splitLines(after);
  const del = (text: string): DiffLine => ({ kind: "del", text });
  const add = (text: string): DiffLine => ({ kind: "add", text });
  if (a.length * b.length > MAX_DIFF_CELLS) return [...a.map(del), ...b.map(add)];
  const common = Array.from({ length: a.length + 1 }, () => new Uint32Array(b.length + 1));
  for (let i = a.length - 1; i >= 0; i--) {
    for (let j = b.length - 1; j >= 0; j--) {
      common[i][j] = a[i] === b[j] ? common[i + 1][j + 1] + 1 : Math.max(common[i + 1][j], common[i][j + 1]);
    }
  }
  const out: DiffLine[] = [];
  let i = 0;
  let j = 0;
  while (i < a.length && j < b.length) {
    if (a[i] === b[j]) {
      out.push({ kind: "same", text: a[i] });
      i++;
      j++;
    } else if (common[i + 1][j] >= common[i][j + 1]) {
      out.push(del(a[i++]));
    } else {
      out.push(add(b[j++]));
    }
  }
  return [...out, ...a.slice(i).map(del), ...b.slice(j).map(add)];
}

import type { TabSummary } from "./pageTypes";
import type { ArenaRunSummary } from "./types/arena";

export type TabMark = "running" | "stale" | "unseen" | null;

export interface TabRowModel {
  prefix: string | null;
  title: string;
  mark: TabMark;
}

export interface TabRowFacts {
  running: boolean;
  unseen: boolean;
}

function titleWithoutNumber(label: string, pr: number): string {
  const num = `#${pr}`;
  if (label.startsWith(`${num} `)) return label.slice(num.length + 1);
  if (label.endsWith(num) && label.length > num.length) return label.slice(0, -num.length);
  return label;
}

export function arenaRunsAcrossTabs(
  summaries: readonly ArenaRunSummary[],
  background: readonly ArenaRunSummary[],
): ArenaRunSummary[] {
  const seen = new Set(summaries.map((s) => s.id));
  return [...summaries, ...background.filter((b) => !seen.has(b.id))];
}

export function tabRowModel(tab: TabSummary, facts: TabRowFacts): TabRowModel {
  const pr = tab.pr_number;
  return {
    prefix: pr != null ? `#${pr}` : null,
    title: pr != null ? titleWithoutNumber(tab.label, pr) : tab.label,
    mark: markFor(tab, facts),
  };
}

function markFor(tab: TabSummary, facts: TabRowFacts): TabMark {
  if (facts.running) return "running";
  if (tab.stale) return "stale";
  if (facts.unseen && !tab.is_active) return "unseen";
  return null;
}

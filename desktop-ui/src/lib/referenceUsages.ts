import {
  findMatchRanges,
  IDENTIFIER_MATCH_OPTIONS,
  type MatchOptions,
} from "./referenceHighlight";

export interface UsageSource {
  rowIdx: number;
  filePath: string;
  lineNum: number | null;
  text: string;
  hunkIdx?: number;
  lineIdx?: number;
}

export interface UsageLine extends UsageSource {
  ranges: Array<[number, number]>;
}

export interface MatchResult {
  lines: UsageLine[];
  total: number;
  capped: boolean;
}

export function collectMatches(
  sources: Iterable<UsageSource>,
  query: string,
  opts: MatchOptions,
  maxMatches = 5000,
): MatchResult {
  const lines: UsageLine[] = [];
  let total = 0;
  let capped = false;
  if (query.length === 0) return { lines, total, capped };
  for (const s of sources) {
    if (total >= maxMatches) {
      capped = true;
      break;
    }
    const ranges = findMatchRanges(s.text, query, opts);
    if (ranges.length === 0) continue;
    let kept = ranges;
    if (total + ranges.length > maxMatches) {
      kept = ranges.slice(0, maxMatches - total);
      capped = true;
    }
    lines.push({ ...s, ranges: kept });
    total += kept.length;
    if (capped) break;
  }
  return { lines, total, capped };
}

export const USAGE_MATCH_CAP = 5000;

export function collectUsageLines(
  sources: Iterable<UsageSource>,
  identifier: string,
  maxMatches = USAGE_MATCH_CAP,
): UsageLine[] {
  return collectMatches(sources, identifier, IDENTIFIER_MATCH_OPTIONS, maxMatches).lines;
}

export interface UsageGroup {
  filePath: string;
  usages: UsageLine[];
}

export interface GroupedUsages {
  groups: UsageGroup[];
  total: number;
  matches: number;
  shown: number;
}

export function groupUsagesByFile(usages: UsageLine[], cap = 100): GroupedUsages {
  const groups: UsageGroup[] = [];
  let shown = 0;
  for (const u of usages) {
    if (shown >= cap) break;
    const last = groups[groups.length - 1];
    if (last && last.filePath === u.filePath) {
      last.usages.push(u);
    } else {
      groups.push({ filePath: u.filePath, usages: [u] });
    }
    shown++;
  }
  const matches = usages.reduce((n, u) => n + u.ranges.length, 0);
  return { groups, total: usages.length, matches, shown };
}

export function usageCountLabel(matches: number, capped: boolean): string {
  return `${matches}${capped ? "+" : ""} ${matches === 1 && !capped ? "usage" : "usages"}`;
}

export function usageOverflowLabel(overflow: number, capped: boolean): string {
  return capped ? `${overflow}+ more` : `+${overflow} more`;
}

export interface UsagePreview {
  prefix: string;
  match: string;
  suffix: string;
}

export function usagePreview(
  text: string,
  range: [number, number],
  maxPrefix = 24,
  maxTotal = 240,
): UsagePreview {
  const [start, end] = range;
  let lead = 0;
  while (lead < start && (text[lead] === " " || text[lead] === "\t")) lead++;
  let prefix = text.slice(lead, start);
  const match = text.slice(start, end);
  let suffix = text.slice(end);
  if (prefix.length > maxPrefix) {
    prefix = "…" + prefix.slice(prefix.length - (maxPrefix - 1));
  }
  const budget = Math.max(0, maxTotal - prefix.length - match.length);
  if (suffix.length > budget) {
    suffix = suffix.slice(0, Math.max(0, budget - 1)) + "…";
  }
  return { prefix, match, suffix };
}

export interface UsageContextLine {
  rowIdx: number;
  lineNum: number | null;
  text: string;
  isMatch: boolean;
}

export function usageContext(
  sources: UsageSource[],
  usage: Pick<UsageSource, "rowIdx" | "filePath" | "lineNum" | "text" | "hunkIdx" | "lineIdx">,
  contextLines = 2,
): UsageContextLine[] {
  const idx = sources.findIndex(
    (s) =>
      s.filePath === usage.filePath &&
      s.rowIdx === usage.rowIdx &&
      s.hunkIdx === usage.hunkIdx &&
      s.lineIdx === usage.lineIdx &&
      s.text === usage.text &&
      s.lineNum === usage.lineNum,
  );
  if (idx === -1) {
    return [{ rowIdx: usage.rowIdx, lineNum: usage.lineNum, text: usage.text, isMatch: true }];
  }
  const anchor = sources[idx];
  const sameRun = (s: UsageSource): boolean =>
    s.filePath === anchor.filePath && s.hunkIdx === anchor.hunkIdx;
  let start = idx;
  while (start > 0 && idx - start < contextLines && sameRun(sources[start - 1])) start--;
  let end = idx;
  while (end < sources.length - 1 && end - idx < contextLines && sameRun(sources[end + 1])) end++;
  const out: UsageContextLine[] = [];
  for (let i = start; i <= end; i++) {
    const s = sources[i];
    out.push({ rowIdx: s.rowIdx, lineNum: s.lineNum, text: s.text, isMatch: i === idx });
  }
  return out;
}

export interface RulerMark {
  rowIdx: number;
  topPx: number;
  count: number;
}

export function buildRulerMarks(
  rows: Array<{ rowIdx: number; offsetPx: number }>,
  totalContentPx: number,
  rulerPx: number,
  markHeightPx = 3,
): RulerMark[] {
  const marks: RulerMark[] = [];
  if (totalContentPx <= 0 || rulerPx <= 0) return marks;
  const maxTop = Math.max(0, rulerPx - markHeightPx);
  let lastTop = -Infinity;
  for (const row of rows) {
    const top = Math.min(
      maxTop,
      Math.max(0, Math.round((row.offsetPx / totalContentPx) * rulerPx)),
    );
    if (top - lastTop < markHeightPx) {
      const last = marks[marks.length - 1];
      if (last) last.count++;
      continue;
    }
    marks.push({ rowIdx: row.rowIdx, topPx: top, count: 1 });
    lastTop = top;
  }
  return marks;
}

export type UsagesPopoverKeyAction = "next" | "prev" | "jump";

export function usagesPopoverKeyAction(
  key: string,
  context: { inField: boolean; diffOnScreen: boolean },
): UsagesPopoverKeyAction | null {
  if (context.inField || !context.diffOnScreen) return null;
  if (key === "ArrowDown") return "next";
  if (key === "ArrowUp") return "prev";
  if (key === "Enter") return "jump";
  return null;
}

export function clampPopoverPosition(
  at: { x: number; y: number },
  box: { w: number; h: number },
  viewport: { w: number; h: number },
  pad = 8,
): { left: number; top: number } {
  const left = Math.max(pad, Math.min(at.x, viewport.w - box.w - pad));
  const top = Math.max(pad, Math.min(at.y, viewport.h - box.h - pad));
  return { left, top };
}

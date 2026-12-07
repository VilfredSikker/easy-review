import { splitRows, type SplitRow } from "$lib/splitRows";
import type { HunkView, Line } from "$lib/pageTypes";
import { profileLogRateLimited } from "$lib/profileLog";
import { elapsedMs, profileStart } from "$lib/profileTimer";

export interface UnifiedPair {
  partner: Line | null;
}

export function computeUnifiedPairs(hunk: HunkView): UnifiedPair[] {
  const lines = hunk.lines;
  const pairs: UnifiedPair[] = new Array(lines.length).fill(null).map(() => ({ partner: null }));
  let i = 0;
  while (i < lines.length) {
    if (lines[i].kind !== "del") {
      i++;
      continue;
    }
    const delStart = i;
    while (i < lines.length && lines[i].kind === "del") i++;
    const addStart = i;
    while (i < lines.length && lines[i].kind === "add") i++;
    const delCount = addStart - delStart;
    const addCount = i - addStart;
    const pairCount = Math.min(delCount, addCount);
    for (let k = 0; k < pairCount; k++) {
      pairs[delStart + k] = { partner: lines[addStart + k] };
      pairs[addStart + k] = { partner: lines[delStart + k] };
    }
  }
  return pairs;
}

const unifiedByHunk = new WeakMap<HunkView, UnifiedPair[]>();
const splitByHunk = new WeakMap<HunkView, SplitRow[]>();

export function unifiedPairsFor(hunk: HunkView): UnifiedPair[] {
  let pairs = unifiedByHunk.get(hunk);
  if (pairs) return pairs;
  const t0 = profileStart();
  pairs = computeUnifiedPairs(hunk);
  unifiedByHunk.set(hunk, pairs);
  if (t0 !== null) {
    profileLogRateLimited("diff_pairing_miss", { layout: "unified", lines: hunk.lines.length, ms: elapsedMs(t0) });
  }
  return pairs;
}

export function splitRowsFor(hunk: HunkView): SplitRow[] {
  let rows = splitByHunk.get(hunk);
  if (rows) return rows;
  const t0 = profileStart();
  rows = splitRows(hunk.lines);
  splitByHunk.set(hunk, rows);
  if (t0 !== null) {
    profileLogRateLimited("diff_pairing_miss", { layout: "split", lines: hunk.lines.length, ms: elapsedMs(t0) });
  }
  return rows;
}

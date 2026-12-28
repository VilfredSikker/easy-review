import type { Hunk } from "$lib/protocol/generated/Hunk";
import type { HunkView, ThreadView } from "$lib/pageTypes";

const HEADER = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/;

function span(hunk: Hunk): { oldStart: number; oldCount: number; newStart: number; newCount: number } {
  const m = HEADER.exec(hunk.header);
  if (!m) return { oldStart: hunk.old_start, oldCount: hunk.old_count, newStart: hunk.new_start, newCount: hunk.new_count };
  return { oldStart: Number(m[1]), oldCount: m[2] === undefined ? 1 : Number(m[2]), newStart: Number(m[3]), newCount: m[4] === undefined ? 1 : Number(m[4]) };
}

export function threadOnHunk(thread: ThreadView, hunk: Hunk, index: number): boolean {
  const line = thread.line > 0 ? thread.line : null;
  const old = thread.old_line ?? null;
  if (line === null && old === null) return thread.hunk_index === index;
  const s = span(hunk);
  if (thread.side?.toUpperCase() === "LEFT") {
    const n = old ?? line;
    return n !== null && n >= s.oldStart && n < s.oldStart + s.oldCount;
  }
  return line !== null && line >= s.newStart && line < s.newStart + s.newCount;
}

export function joinThreads(hunks: readonly Hunk[], threads: readonly ThreadView[]): HunkView[] {
  return hunks.map((hunk, index) => ({
    ...hunk,
    threads: threads
      .filter((thread) => threadOnHunk(thread, hunk, index))
      .map((thread) => (thread.side ? thread : { ...thread, side: "RIGHT" })),
  }));
}

const NONE: readonly ThreadView[] = [];
const byFile = new WeakMap<readonly ThreadView[], Map<string, ThreadView[]>>();
let lastGroups = new Map<string, ThreadView[]>();
const joined = new WeakMap<readonly Hunk[], { threads: readonly ThreadView[]; hunks: HunkView[] }>();

export function threadsOn(threads: readonly ThreadView[], path: string): readonly ThreadView[] {
  let groups = byFile.get(threads);
  if (!groups) {
    groups = new Map();
    for (const thread of threads) {
      const group = groups.get(thread.file);
      if (group) group.push(thread);
      else groups.set(thread.file, [thread]);
    }
    for (const [file, group] of groups) {
      const prior = lastGroups.get(file);
      if (prior && sameItems(prior, group)) groups.set(file, prior);
    }
    lastGroups = groups;
    byFile.set(threads, groups);
  }
  return groups.get(path) ?? NONE;
}

function sameItems<T>(a: readonly T[], b: readonly T[]): boolean {
  return a.length === b.length && a.every((item, i) => item === b[i]);
}

export function joinedHunks(hunks: readonly Hunk[], threads: readonly ThreadView[]): HunkView[] {
  const held = joined.get(hunks);
  if (held && held.threads === threads) return held.hunks;
  const next = joinThreads(hunks, threads);
  joined.set(hunks, { threads, hunks: next });
  return next;
}

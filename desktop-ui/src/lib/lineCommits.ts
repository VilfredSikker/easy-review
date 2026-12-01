import { invoke } from "@tauri-apps/api/core";

export interface BlameSpan {
  start: number;
  len: number;
  commit: number;
}

export interface LineCommits {
  path: string;
  cache_key: string;
  unavailable: string | null;
  commits: string[];
  added: BlameSpan[];
  deleted: BlameSpan[];
  deleted_attributed: boolean;
}

export function fetchLineCommits(path: string, cacheKey: string): Promise<LineCommits> {
  return invoke<LineCommits>("line_commits", { path, cacheKey });
}

export function lineCommitsCurrent(result: LineCommits, path: string, cacheKey: string): boolean {
  return result.path === path && result.cache_key === cacheKey;
}

export function lineCommitSha(result: LineCommits, side: "add" | "del", line: number): string | null {
  const spans = side === "add" ? result.added : result.deleted;
  let lo = 0;
  let hi = spans.length - 1;
  while (lo <= hi) {
    const mid = (lo + hi) >> 1;
    const span = spans[mid];
    if (line < span.start) hi = mid - 1;
    else if (line >= span.start + span.len) lo = mid + 1;
    else return result.commits[span.commit] ?? null;
  }
  return null;
}

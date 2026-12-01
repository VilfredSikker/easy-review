import type { AppSnapshot, CommitSummary, FileSnapshot } from "./types";

type DiffModeName = AppSnapshot["mode"];

export function visibleDiffFiles<F extends Pick<FileSnapshot, "reviewed">>(
  files: F[],
  hideReviewed: boolean,
  mode: DiffModeName,
): F[] {
  if (!hideReviewed || mode === "tour") return files;
  return files.filter((f) => !f.reviewed);
}

export function nextVisibleFile<F extends Pick<FileSnapshot, "path">>(
  ordered: readonly F[],
  visible: readonly F[],
  path: string,
): F | null {
  const shown = new Set(visible.map((f) => f.path));
  const at = ordered.findIndex((f) => f.path === path);
  if (at === -1) return null;
  for (let j = at + 1; j < ordered.length; j++) if (shown.has(ordered[j].path)) return ordered[j];
  for (let j = at; j >= 0; j--) if (shown.has(ordered[j].path)) return ordered[j];
  return null;
}

export type DiffEmptyState = "all-reviewed" | "nothing-staged" | "no-changes";

export function diffEmptyState(mode: DiffModeName, totalFiles: number): DiffEmptyState {
  if (totalFiles > 0) return "all-reviewed";
  return mode === "staged" ? "nothing-staged" : "no-changes";
}

export const DIFF_EMPTY_TEXT: Record<DiffEmptyState, string> = {
  "all-reviewed": "All files reviewed. Turn off “Hide reviewed” to see them again.",
  "nothing-staged": "Nothing staged. Stage hunks from the Unstaged scope or with git add.",
  "no-changes": "No changes",
};

export interface CommitChip {
  sha: string;
  colorIndex: number | null;
}

export type CommitNote =
  | { kind: "commit"; chip: CommitChip; title: string }
  | { kind: "legend"; chips: CommitChip[] }
  | null;

const SHORT_SHA = 7;

export function commitNote(
  commits: readonly Pick<CommitSummary, "sha" | "title">[],
  selectedSha: string | null | undefined,
  markLines: boolean,
): CommitNote {
  if (selectedSha) {
    const i = commits.findIndex((c) => c.sha === selectedSha);
    return {
      kind: "commit",
      chip: { sha: selectedSha.slice(0, SHORT_SHA), colorIndex: i >= 0 ? i : null },
      title: i >= 0 ? commits[i].title : "",
    };
  }
  if (markLines && commits.length > 0) {
    return {
      kind: "legend",
      chips: commits.map((c, i) => ({ sha: c.sha.slice(0, SHORT_SHA), colorIndex: i })),
    };
  }
  return null;
}

export function reviewedCount(files: readonly Pick<FileSnapshot, "reviewed">[]): number {
  let n = 0;
  for (const f of files) if (f.reviewed) n++;
  return n;
}

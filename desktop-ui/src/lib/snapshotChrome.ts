import type { AppSnapshot } from "./types";

export type SnapshotViewParts = {
  active_tab: number;
  repo_root: string;
  pr_number: number | null;
  branch: string;
  mode: string;
};

export function snapshotViewParts(snap: AppSnapshot): SnapshotViewParts {
  const tab =
    snap.tabs?.find((t) => t.is_active) ??
    (typeof snap.active_tab === "number" ? snap.tabs?.[snap.active_tab] : undefined);
  return {
    active_tab: snap.active_tab,
    repo_root: tab?.repo_root ?? "",
    pr_number: tab?.pr_number ?? null,
    branch: tab?.branch ?? "",
    mode: snap.mode ?? "",
  };
}

export function snapshotViewIdentity(snap: AppSnapshot): string {
  const p = snapshotViewParts(snap);
  return `${p.active_tab}|${p.repo_root}|${p.pr_number ?? ""}|${p.branch}|${p.mode}`;
}

export type ChromeMergeAiSource = "prev" | "next";

export function mergeChromeSnapshot(
  prev: AppSnapshot,
  next: AppSnapshot,
  aiSource: ChromeMergeAiSource = "prev",
): AppSnapshot {
  return {
    ...next,
    mode: prev.mode,
    branch: prev.branch.trim() ? prev.branch : next.branch,
    base: prev.base.trim() ? prev.base : next.base,
    input_mode: prev.input_mode,
    files: prev.files,
    preview_context_key: prev.preview_context_key,
    selected_file: prev.selected_file,
    current_hunk: prev.current_hunk,
    filter: prev.filter,
    reviewed_count: prev.reviewed_count,
    total_count: prev.total_count,
    ai: aiSource === "next" ? next.ai : prev.ai,
    pr: aiSource === "next" ? next.pr : prev.pr,
    ui_annotations: aiSource === "next" ? next.ui_annotations : prev.ui_annotations,
    browser: aiSource === "next" ? next.browser : prev.browser,
    filter_suggestions: prev.filter_suggestions,
    commits: prev.commits,
    selected_commit_sha: prev.selected_commit_sha,
    unstaged_stat: prev.unstaged_stat,
    staged_stat: prev.staged_stat,
    other_bucket: aiSource === "next" ? next.other_bucket : prev.other_bucket,
    local_branch_divergence:
      aiSource === "next"
        ? next.local_branch_divergence
        : mergeLocalBranchDivergence(prev.local_branch_divergence, next.local_branch_divergence),
  };
}

function mergeLocalBranchDivergence(
  prev: AppSnapshot["local_branch_divergence"],
  next: AppSnapshot["local_branch_divergence"],
): AppSnapshot["local_branch_divergence"] {
  if (!next || next.unstaged_files !== undefined) return next;
  return prev?.unstaged_files === undefined ? next : { ...next, unstaged_files: prev.unstaged_files };
}

export function canChromeMerge(
  prev: AppSnapshot | null,
  next: AppSnapshot,
  opts: { chromeOnly: boolean; contentChanged: boolean },
): boolean {
  if (prev === null) return false;
  if (!(opts.chromeOnly || !opts.contentChanged)) return false;
  return snapshotViewIdentity(prev) === snapshotViewIdentity(next);
}

export function canChromeMergeTakingNextAi(
  prev: AppSnapshot | null,
  next: AppSnapshot,
  opts: { chromeOnly: boolean; contentChanged: boolean },
): boolean {
  if (prev === null) return false;
  if (!(opts.chromeOnly || !opts.contentChanged)) return false;
  return snapshotViewIdentity(prev) !== snapshotViewIdentity(next);
}

export function shouldDeferChromeIdentityChange(
  prev: AppSnapshot | null,
  next: AppSnapshot,
  opts: { chromeOnly: boolean; contentChanged: boolean },
): boolean {
  return opts.chromeOnly && canChromeMergeTakingNextAi(prev, next, opts);
}

export function isStaleSnapshotGeneration(
  captured: number,
  current: number,
): boolean {
  return captured !== current;
}

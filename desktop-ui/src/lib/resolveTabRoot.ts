import type { AppSnapshot, TabSummary } from "./types";

export function resolveTabRoot(
  snapshot: AppSnapshot | null | undefined,
  activeTab: TabSummary | undefined,
): string {
  const branch = snapshot?.branch ?? activeTab?.branch ?? null;
  const fromWorktree =
    branch != null
      ? snapshot?.worktrees?.find((w) => w.branch === branch)?.path
      : undefined;
  return fromWorktree?.trim() || activeTab?.repo_root?.trim() || "";
}

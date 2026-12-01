import type { AppSnapshot } from "./types";

export function githubCommentsAutoPullKey(
  snapshot: Pick<AppSnapshot, "branch" | "pr" | "github" | "tabs" | "active_tab"> | null,
): string | null {
  if (!snapshot?.branch) return null;

  const activeTab =
    snapshot.tabs?.find((t) => t.is_active) ??
    (typeof snapshot.active_tab === "number" ? snapshot.tabs?.[snapshot.active_tab] : undefined);

  const pr = snapshot.pr?.number ?? activeTab?.pr_number ?? snapshot.github?.number ?? null;
  if (!pr) return null;

  const repoKey = activeTab?.remote || activeTab?.repo_root || "unknown";
  return `${repoKey}:${snapshot.branch}:${pr}`;
}

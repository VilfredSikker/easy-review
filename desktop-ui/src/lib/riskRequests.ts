import type { PageView } from "$lib/pageTypes";

export interface RiskTarget {
  repoRoot: string;
  remoteRepo: string | null;
}

export function riskTarget(snapshot: PageView | null): RiskTarget | null {
  const tab = snapshot?.tabs.find((t) => t.is_active);
  if (!tab) return null;
  return { repoRoot: tab.repo_root, remoteRepo: tab.kind === "remote_pr" ? tab.remote : null };
}

export function changedPaths(snapshot: PageView | null): string[] {
  return snapshot?.files.map((f) => f.path) ?? [];
}

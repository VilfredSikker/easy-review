import type { TabRow } from "$lib/protocol/generated/TabRow";
import type { PageView, TabSummary } from "$lib/pageTypes";

export function tabIdentity(row: TabRow): string {
  const kind = row.kind === "local_pr" ? "local_branch" : row.kind;
  return `${row.repo_root}|${kind}|${row.pr_number ?? row.branch ?? ""}`;
}

export function viewTabIdentity(snap: Pick<PageView, "tabs" | "active_tab"> | null): string | null {
  if (!snap) return null;
  const tab: TabSummary | undefined = snap.tabs.find((t) => t.is_active) ?? snap.tabs[snap.active_tab];
  if (!tab) return null;
  return `${tab.repo_root}|${tab.kind}|${tab.pr_number ?? tab.branch ?? ""}`;
}

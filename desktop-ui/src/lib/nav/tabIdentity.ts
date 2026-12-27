import type { TabKind } from "$lib/protocol/generated/TabKind";
import type { TabRow } from "$lib/protocol/generated/TabRow";
import type { PageView, TabSummary } from "$lib/pageTypes";

type IdentityFields = Pick<TabRow, "repo_root" | "branch" | "pr_number"> & { kind: TabKind };

export function tabIdentity(tab: IdentityFields): string {
  const kind = tab.kind === "local_pr" ? "local_branch" : tab.kind;
  return `${tab.repo_root}|${kind}|${tab.pr_number ?? tab.branch ?? ""}`;
}

export function viewTabIdentity(snap: Pick<PageView, "tabs" | "active_tab"> | null): string | null {
  if (!snap) return null;
  const tab: TabSummary | undefined = snap.tabs.find((t) => t.is_active) ?? snap.tabs[snap.active_tab];
  return tab ? tabIdentity(tab) : null;
}

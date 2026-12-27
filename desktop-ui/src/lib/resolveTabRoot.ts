import { sidebarWorktrees } from "./sidebarReads";
import type { PageView, TabSummary } from "./pageTypes";

export function resolveTabRoot(
  snapshot: PageView | null | undefined,
  activeTab: TabSummary | undefined,
): string {
  const branch = snapshot?.branch || activeTab?.branch || null;
  const fromWorktree =
    branch != null
      ? sidebarWorktrees(snapshot).find((w) => w.branch === branch)?.path
      : undefined;
  return fromWorktree?.trim() || activeTab?.repo_root?.trim() || "";
}

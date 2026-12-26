import type { FeatureFlagsView, PageView, TabSummary } from "../pageTypes";

export type ReviewPage = "overview" | "tour" | "diff";

export function reviewPageAvailable(
  page: ReviewPage,
  features: Pick<FeatureFlagsView, "viewTour"> | null | undefined,
): boolean {
  if (page !== "tour") return true;
  return features?.viewTour ?? true;
}

export function reviewPageTabKey(snap: Pick<PageView, "tabs" | "active_tab"> | null): string | null {
  if (!snap) return null;
  const tab: TabSummary | undefined =
    snap.tabs.find((t) => t.is_active) ?? snap.tabs[snap.active_tab];
  if (!tab) return null;
  return `${tab.repo_root}|${tab.kind}|${tab.pr_number ?? tab.branch ?? ""}`;
}

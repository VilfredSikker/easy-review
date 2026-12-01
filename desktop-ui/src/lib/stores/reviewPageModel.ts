import type { AppSnapshot, TabSummary } from "../types";
import type { MainViewMode } from "./app.svelte";

export type ReviewPage = "overview" | "tour" | "diff";

export interface SetModeArgs {
  mode: "tour" | "branch" | "pr_diff";
  prNumber?: number | null;
}

type ModeSnapshot = Pick<
  AppSnapshot,
  "mode" | "tour" | "features" | "detected_pr_number" | "github" | "pr"
>;

export function isReviewMainView(view: MainViewMode): boolean {
  return view === "overview" || view === "diff";
}

export function currentReviewPage(
  view: MainViewMode,
  mode: AppSnapshot["mode"] | undefined,
): ReviewPage | null {
  if (view === "overview") return "overview";
  if (view !== "diff") return null;
  return mode === "tour" ? "tour" : "diff";
}

export function reviewPageAvailable(
  page: ReviewPage,
  snap: ModeSnapshot | null,
  overviewRendered = false,
): boolean {
  if (page === "overview") return overviewRendered;
  if (page !== "tour") return true;
  return snap?.features?.viewTour ?? true;
}

export function setModeArgsFor(page: ReviewPage, snap: ModeSnapshot): SetModeArgs | null {
  if (page === "tour") return snap.mode === "tour" ? null : { mode: "tour" };
  if (page === "overview" || snap.mode !== "tour") return null;
  if (snap.tour?.scope === "pr") {
    const prNumber =
      snap.detected_pr_number ?? snap.github?.number ?? snap.pr?.number ?? null;
    return { mode: "pr_diff", prNumber };
  }
  return { mode: "branch" };
}

export function reviewPageTabKey(snap: Pick<AppSnapshot, "tabs" | "active_tab"> | null): string | null {
  if (!snap) return null;
  const tab: TabSummary | undefined =
    snap.tabs.find((t) => t.is_active) ?? snap.tabs[snap.active_tab];
  if (!tab) return null;
  return `${tab.repo_root}|${tab.kind}|${tab.pr_number ?? tab.branch ?? ""}`;
}

export class ReviewPageMemory {
  private onOverview = new Set<string>();
  private visited = new Set<string>();
  private activeKey: string | null = null;

  follow(key: string | null, view: MainViewMode, overviewAvailable = true): MainViewMode | null {
    if (key === this.activeKey) return null;
    const leaving = this.activeKey;
    this.activeKey = key;
    if (!isReviewMainView(view)) return null;
    if (leaving !== null) {
      this.visited.add(leaving);
      if (view === "overview") this.onOverview.add(leaving);
      else this.onOverview.delete(leaving);
    }
    if (key === null) return null;
    if (!this.visited.has(key) && overviewAvailable) {
      this.visited.add(key);
      this.onOverview.add(key);
    }
    const next: MainViewMode = this.onOverview.has(key) ? "overview" : "diff";
    return next === view ? null : next;
  }
}

export type ReviewLayer = "shown" | "hidden" | "absent";

export interface ReviewLayers {
  diff: ReviewLayer;
  overview: ReviewLayer;
}

export function reviewLayers(view: MainViewMode, overviewVisited: boolean): ReviewLayers {
  if (view === "diff") {
    return { diff: "shown", overview: overviewVisited ? "hidden" : "absent" };
  }
  if (view === "overview") return { diff: "hidden", overview: "shown" };
  return { diff: "absent", overview: "absent" };
}

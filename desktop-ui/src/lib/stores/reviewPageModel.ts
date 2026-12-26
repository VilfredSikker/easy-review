// The review page (Overview / Tour / Diff) is shell state, not a diff mode:
// Overview is a frontend-only page, and Tour and Diff are the engine's own
// `DiffMode::Tour` and the mode it returns to. Keeping Overview out of the
// engine's mode set is what ADR 0068 asks for, so this module translates a page
// into a main view plus, at most, one `set_mode`.

import { detectedPrNumber, type DetectView } from "../sidebarReads";
import type { PageView, FeatureFlagsView, TabSummary } from "../pageTypes";
import type { MainViewMode } from "$lib/viewMode";

export type ReviewPage = "overview" | "tour" | "diff";

export interface SetModeArgs {
  mode: "tour" | "branch" | "pr_diff";
  prNumber?: number | null;
}

type ModeView = Pick<PageView, "mode" | "tour" | "features" | "github" | "pr"> & DetectView;

export function isReviewMainView(view: MainViewMode): boolean {
  return view === "overview" || view === "diff";
}

export function currentReviewPage(
  view: MainViewMode,
  mode: PageView["mode"] | undefined,
  waitingFor: ReviewPage | null = null,
): ReviewPage | null {
  if (view === "overview") return "overview";
  if (view !== "diff") return null;
  if (waitingFor) return waitingFor;
  return mode === "tour" ? "tour" : "diff";
}

/**
 * Tour is off when the view is disabled in settings; `set_mode tour` would only
 * error. Overview is off until a component that renders it has registered: the
 * shell sends any main view it does not know to the Export page, so switching
 * to an unrendered Overview would open the wrong page and drop the right rail.
 */
export function reviewPageAvailable(
  page: ReviewPage,
  features: Pick<FeatureFlagsView, "viewTour"> | null | undefined,
  overviewRendered = false,
): boolean {
  if (page === "overview") return overviewRendered;
  if (page !== "tour") return true;
  return features?.viewTour ?? true;
}

/**
 * The `set_mode` that reaches `page`, or null when the engine's mode already
 * fits it. Leaving Tour returns to the diff the tour was generated from
 * (`tour_is_pr`, ADR 0025), not to whatever mode preceded it, so a PR tour
 * never drops the reader into the local branch diff.
 */
export function setModeArgsFor(page: ReviewPage, snap: ModeView): SetModeArgs | null {
  if (page === "tour") return snap.mode === "tour" ? null : { mode: "tour" };
  if (page === "overview" || snap.mode !== "tour") return null;
  if (snap.tour?.scope === "pr") {
    const prNumber =
      detectedPrNumber(snap) ?? snap.github?.number ?? snap.pr?.number ?? null;
    return { mode: "pr_diff", prNumber };
  }
  return { mode: "branch" };
}

export interface ModeAsk {
  tab: string | null;
  page: ReviewPage;
  mode: PageView["mode"];
  from: PageView["mode"];
  settled: boolean;
}

export interface ReviewPageSwitchDeps {
  snap: () => ModeView | null;
  setMainView: (view: MainViewMode, page: ReviewPage) => void;
  setMode: (args: SetModeArgs) => Promise<void>;
  ask: { get: () => ModeAsk | null; set: (ask: ModeAsk | null) => void };
  later?: (ms: number, run: () => void) => void;
}

const PAINTED_MODE: Record<SetModeArgs["mode"], PageView["mode"]> = {
  tour: "tour",
  branch: "branch",
  pr_diff: "pr",
};

export const SETTLED_ASK_GRACE_MS = 3_000;

export class ReviewPageSwitch {
  constructor(private readonly deps: ReviewPageSwitchDeps) {}

  show(page: ReviewPage): void {
    const painted = this.deps.snap();
    this.deps.setMainView(page === "overview" ? "overview" : "diff", page);
    if (!painted) return;
    const asked = this.standing(painted);
    const snap = asked ? { ...painted, mode: asked.mode } : painted;
    const args = setModeArgsFor(page, snap);
    if (!args) return;
    const ask: ModeAsk = {
      tab: reviewPageTabKey(painted),
      page,
      mode: PAINTED_MODE[args.mode],
      from: painted.mode,
      settled: false,
    };
    this.deps.ask.set(ask);
    this.deps.setMode(args).then(
      () => this.settle(ask),
      () => this.drop(ask),
    );
  }

  waitingFor(painted: ModeView | null): ReviewPage | null {
    if (!painted) return null;
    const asked = this.standing(painted);
    return asked && asked.mode !== painted.mode ? asked.page : null;
  }

  private standing(painted: ModeView): ModeAsk | null {
    const asked = this.deps.ask.get();
    if (!asked || asked.tab !== reviewPageTabKey(painted)) return null;
    if (asked.settled && painted.mode !== asked.from) return null;
    return asked;
  }

  private settle(ask: ModeAsk): void {
    if (this.deps.ask.get() !== ask) return;
    const settled = { ...ask, settled: true };
    this.deps.ask.set(settled);
    const later = this.deps.later ?? ((ms, run) => void setTimeout(run, ms));
    later(SETTLED_ASK_GRACE_MS, () => this.drop(settled));
  }

  private drop(ask: ModeAsk): void {
    if (this.deps.ask.get() === ask) this.deps.ask.set(null);
  }
}

/**
 * Identifies a tab across reorders and closes of its neighbours, which shift
 * `idx`. Two tabs on the same target share a key; they would also share a
 * review, so sharing the remembered page is harmless.
 */
export function reviewPageTabKey(snap: Pick<PageView, "tabs" | "active_tab"> | null): string | null {
  if (!snap) return null;
  const tab: TabSummary | undefined =
    snap.tabs.find((t) => t.is_active) ?? snap.tabs[snap.active_tab];
  if (!tab) return null;
  return `${tab.repo_root}|${tab.kind}|${tab.pr_number ?? tab.branch ?? ""}`;
}

/**
 * Remembers, per tab, the page the reader left it on. Tour versus Diff needs no
 * memory here: the engine keeps each tab's mode, so a tab left on its Tour comes
 * back in `DiffMode::Tour` by itself. What is remembered is Overview or not, and
 * whether the tab has been visited at all: a tab seen for the first time opens
 * on the Overview, since a fresh review starts from the summary, not the diff.
 */
export class ReviewPageMemory {
  private onOverview = new Set<string>();
  private visited = new Set<string>();
  private activeKey: string | null = null;

  /**
   * Note that `key` is now the active tab. Returns the main view to switch to,
   * or null to leave the current one. A non-review main view (Settings,
   * Export…) is left alone: the reader opened it on purpose, and switching
   * tabs under it should not close it. `overviewAvailable` is false until the
   * Overview can be drawn; a tab first seen then stays unvisited, so it still
   * gets the Overview default once it can.
   */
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
  waiting: boolean;
}

/**
 * Which review pages stay mounted under `view`. Unmounting the diff for the
 * Overview threw away its row model, measured heights and scroll, so coming
 * back rebuilt all three from a snapshot it already had; hiding it keeps them.
 * The Overview mounts on its first visit and then stays, for its own scroll.
 * Every other main view still replaces both.
 */
export function reviewLayers(view: MainViewMode, overviewVisited: boolean, waiting = false): ReviewLayers {
  if (view === "diff") {
    const overview = overviewVisited ? "hidden" : "absent";
    return waiting ? { diff: "hidden", overview, waiting } : { diff: "shown", overview, waiting };
  }
  if (view === "overview") return { diff: "hidden", overview: "shown", waiting: false };
  return { diff: "absent", overview: "absent", waiting: false };
}

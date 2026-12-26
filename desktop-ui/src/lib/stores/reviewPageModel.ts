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

export function reviewPageAvailable(
  page: ReviewPage,
  features: Pick<FeatureFlagsView, "viewTour"> | null | undefined,
): boolean {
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

export type ReviewLayer = "shown" | "hidden";

export interface ReviewLayers {
  diff: ReviewLayer;
  waiting: boolean;
}

export function reviewLayers(page: ReviewPage, waiting = false): ReviewLayers {
  if (page === "overview") return { diff: "hidden", waiting: false };
  return { diff: waiting ? "hidden" : "shown", waiting };
}

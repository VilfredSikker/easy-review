import { app } from "./app.svelte";
import {
  currentReviewPage,
  reviewLayers,
  reviewPageAvailable,
  setModeArgsFor,
  type ReviewLayers,
  type ReviewPage,
} from "./reviewPageModel";

export type { ReviewPage };

let overviewRendered = $state(false);
let overviewVisited = $state(false);

export const reviewPage = {
  get current(): ReviewPage | null {
    return currentReviewPage(app.mainView, app.snapshot?.mode);
  },

  get layers(): ReviewLayers {
    return reviewLayers(app.mainView, overviewVisited);
  },

  available(page: ReviewPage): boolean {
    return reviewPageAvailable(page, app.snapshot, overviewRendered);
  },

  registerOverview(): void {
    overviewRendered = true;
  },

  noteOverviewShown(): void {
    overviewVisited = true;
  },

  show(page: ReviewPage): void {
    const snap = app.snapshot;
    if (!reviewPageAvailable(page, snap, overviewRendered)) return;
    app.setMainView(page === "overview" ? "overview" : "diff");
    const args = snap ? setModeArgsFor(page, snap) : null;
    if (args) void app.cmd("set_mode", { ...args });
  },
};

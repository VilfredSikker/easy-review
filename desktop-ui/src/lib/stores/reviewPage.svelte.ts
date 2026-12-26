import { app } from "./app.svelte";
import { pageView } from "./pageView.svelte";
import { reviewPageIsAvailable } from "./reviewPageAvailability.svelte";
import {
  currentReviewPage,
  reviewLayers,
  ReviewPageSwitch,
  type ModeAsk,
  type ReviewLayers,
  type ReviewPage,
} from "./reviewPageModel";

export type { ReviewPage };

let modeAsk = $state.raw<ModeAsk | null>(null);

const pageSwitch = new ReviewPageSwitch({
  snap: () => pageView.current,
  setMainView: (view, page) => app.setMainView(view, page),
  setMode: (args) => app.cmd("set_mode", { ...args }, { throwOnError: true }),
  ask: {
    get: () => modeAsk,
    set: (ask) => {
      modeAsk = ask;
    },
  },
});

export const reviewPage = {
  get current(): ReviewPage | null {
    return currentReviewPage(app.mainView, pageView.current?.mode, pageSwitch.waitingFor(pageView.current));
  },

  layers(page: ReviewPage): ReviewLayers {
    return reviewLayers(page, pageSwitch.waitingFor(pageView.current) !== null);
  },

  available(page: ReviewPage): boolean {
    return reviewPageIsAvailable(page);
  },

  show(page: ReviewPage): void {
    if (reviewPageIsAvailable(page)) pageSwitch.show(page);
  },
};

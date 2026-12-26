import { app } from "./app.svelte";
import { reviewPageIsAvailable } from "./reviewPageAvailability.svelte";
import type { ReviewPage } from "./reviewPageModel";

export type { ReviewPage };

export const reviewPage = {
  get current(): ReviewPage | null {
    return app.reviewPage();
  },

  available(page: ReviewPage): boolean {
    return reviewPageIsAvailable(page);
  },

  show(page: ReviewPage): Promise<void> {
    if (!reviewPageIsAvailable(page)) return Promise.resolve();
    return app.setMainView(page === "overview" ? "overview" : "diff", page);
  },
};

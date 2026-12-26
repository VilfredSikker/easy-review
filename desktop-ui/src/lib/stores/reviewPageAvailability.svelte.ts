import { reviewPageAvailable, type ReviewPage } from "./reviewPageModel";
import { sessionResource } from "./sessionResource.svelte";

let overviewRendered = $state(false);

export function reviewPageIsAvailable(page: ReviewPage): boolean {
  return reviewPageAvailable(page, sessionResource.features, overviewRendered);
}

export function markOverviewRendered(): void {
  overviewRendered = true;
}

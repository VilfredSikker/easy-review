import { reviewPageAvailable, type ReviewPage } from "./reviewPageModel";
import { sessionResource } from "./sessionResource.svelte";

export function reviewPageIsAvailable(page: ReviewPage): boolean {
  return reviewPageAvailable(page, sessionResource.features);
}

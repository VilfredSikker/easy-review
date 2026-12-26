import { showPage } from "$lib/nav/entryPoints";
import type { Navigator } from "$lib/nav/navigator";
import type { ReviewPageName } from "$lib/nav/routes";
import { reviewPageIsAvailable } from "./reviewPageAvailability.svelte";

export function showReviewPage(nav: Navigator, page: ReviewPageName): Promise<void> {
  return reviewPageIsAvailable(page) ? showPage(nav, page) : Promise.resolve();
}

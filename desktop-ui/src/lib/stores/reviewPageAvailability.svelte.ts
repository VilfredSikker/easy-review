import { reviewPageAvailable, type ReviewPageName } from "$lib/nav/routes";
import { sessionResource } from "./sessionResource.svelte";

export function reviewPageIsAvailable(page: ReviewPageName): boolean {
  return reviewPageAvailable(page, sessionResource.features);
}

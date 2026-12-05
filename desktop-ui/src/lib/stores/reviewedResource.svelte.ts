// The diff overlay lays the file rows down first; the marks go over them.
import { diffResource } from "./diffResource.svelte";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import { app } from "./app.svelte";
import { pageView } from "./pageView.svelte";
import { ReviewedAdapter, reviewedKey } from "./reviewedAdapter";
import { resources } from "./resourceStore";
import { tabsResource } from "./tabsResource.svelte";

export const reviewedResource = new ReviewedAdapter({
  store: resources,
  activeKey: () => tabsResource.activeKey,
  rowsHeld: () => diffResource.held() !== null,
});

function showReviewed(key: TabKey | null): (() => void) | undefined {
  return key === null ? undefined : resources.show(reviewedKey(key));
}

pageView.overlay((snap) => reviewedResource.overlay(snap));
app.routeCmds((command, args) => reviewedResource.route(command, args));
$effect.root(() => {
  $effect(() => showReviewed(tabsResource.activeKey));
});

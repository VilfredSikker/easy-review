import type { PageView, TabSummary } from "$lib/pageTypes";
import type { ResourceClient } from "$lib/protocol/client";
import { followActivePendingReview } from "./pendingReview.svelte";
import { PrAdapter } from "./prAdapter";
import { showPrStatus } from "./prStatusShown.svelte";
import { ResourceStore } from "./resourceStore";

const TAB: TabSummary = {
  idx: 0,
  label: "#7",
  kind: "remote_pr",
  branch: "feature",
  pr_number: 7,
  remote: "o/r",
  repo_root: "/repo",
  is_active: true,
  change_token: "",
};

export function openIdlePrTab(client: ResourceClient): () => void {
  const store = new ResourceStore(client);
  const adapter = new PrAdapter({
    store,
    activeKey: () => 1,
    activeTab: () => TAB,
    repoRemote: () => "o/r",
    heldPrs: () => [],
  });
  const base = { tabs: [TAB], active_tab: 0, branch: "feature", local_branch: null } as unknown as PageView;
  const view = $derived(adapter.overlay(base));
  return $effect.root(() => {
    const release = showPrStatus(() => view, adapter, store);
    followActivePendingReview(
      () => view,
      () => 1,
    );
    return release;
  });
}

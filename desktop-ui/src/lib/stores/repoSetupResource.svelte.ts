import { app } from "./app.svelte";
import { RepoSetupAdapter } from "./repoSetupAdapter";
import { resources } from "./resourceStore";
import { tabsResource } from "./tabsResource.svelte";

export const repoSetupResource = new RepoSetupAdapter({
  store: resources,
  activeTab: () => tabsResource.tabs.find((tab) => tab.is_active) ?? null,
  report: (message) => app.showToast("error", message),
});

export const repoSetupPanel = $state({ open: false });

export function openRepoSetup(): void {
  repoSetupPanel.open = true;
  void repoSetupResource.recheck();
}

export function closeRepoSetup(): void {
  repoSetupPanel.open = false;
}

$effect.root(() => {
  $effect(() => repoSetupResource.follow());
});

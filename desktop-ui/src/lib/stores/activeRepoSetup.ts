import { app } from "./app.svelte";
import { RepoSetupAdapter } from "./repoSetupAdapter";
import { resources } from "./resourceStore";
import { tabsResource } from "./tabsResource.svelte";

export function activeRepoRoot(): string {
  return tabsResource.tabs.find((tab) => tab.is_active)?.repo_root ?? "";
}

export function activeRepoSetup(): RepoSetupAdapter {
  return new RepoSetupAdapter({
    store: resources,
    root: activeRepoRoot,
    report: (message) => app.showToast("error", message),
  });
}

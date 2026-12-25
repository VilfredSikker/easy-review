import { inboxReturnView } from "$lib/inboxNav";
import type { RepoHomeTabId } from "$lib/repoHomeModel";
import type { MainViewMode } from "$lib/viewMode";
import { app } from "./app.svelte";
import { reviewPageIsAvailable } from "./reviewPageAvailability.svelte";

export const repoHome = $state<{ projectId: string | null; tab: RepoHomeTabId }>({
  projectId: null,
  tab: "overview",
});

let viewBefore: MainViewMode | null = null;

export function openRepoHome(projectId: string): void {
  if (repoHome.projectId !== projectId) repoHome.tab = "overview";
  repoHome.projectId = projectId;
  if (app.mainView !== "repo-home") viewBefore = app.mainView;
  app.showEmptyState = false;
  app.setMainView("repo-home");
}

export function closeRepoHome(): void {
  if (app.mainView !== "repo-home") return;
  const before = viewBefore;
  viewBefore = null;
  app.setMainView(inboxReturnView(before, reviewPageIsAvailable("overview"), "repo-home"));
}

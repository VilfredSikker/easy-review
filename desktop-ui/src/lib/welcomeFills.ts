import { app } from "$lib/stores/app.svelte";
import { pageView } from "$lib/stores/pageView.svelte";
import { sidebarProjects, sidebarProjectsLoaded } from "$lib/sidebarReads";
import { welcomeFillsWindow } from "$lib/welcomeVisibility";

export function welcomeFillsNow(): boolean {
  return welcomeFillsWindow({
    loading: !sidebarProjectsLoaded(),
    projects: sidebarProjects(pageView.current).length,
    asked: app.showEmptyState,
  });
}

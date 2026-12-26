import { sidebarProjects } from "$lib/sidebarReads";
import { app } from "./app.svelte";
import { KnowledgeAdapter } from "./knowledgeAdapter";
import { pageView } from "./pageView.svelte";
import { repoHome } from "./repoHome.svelte";
import { resources } from "./resourceStore";

export const knowledgeResource = new KnowledgeAdapter({
  store: resources,
  project: () =>
    app.mainView === "repo-home"
      ? (sidebarProjects(pageView.current).find((project) => project.id === repoHome.projectId) ?? null)
      : null,
  report: (message) => app.showToast("error", message),
});

$effect.root(() => {
  $effect(() => knowledgeResource.follow());
});

<script lang="ts">
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { repoHome } from "$lib/stores/repoHome.svelte";
  import { resources } from "$lib/stores/resourceStore";
  import { shownTab } from "$lib/repoHomeModel";
  import { repoSetupKey } from "$lib/repoSetup";
  import { sidebarProjects } from "$lib/sidebarReads";
  import { errorText } from "$lib/stores/settingsAdapter";
  import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
  import RepoHomeHeader from "./RepoHomeHeader.svelte";
  import { repoHomeTabs } from "./repoHomeTabs";

  const project = $derived(sidebarProjects(pageView.current).find((p) => p.id === repoHome.projectId));
  const root = $derived(project && !project.remote_only ? project.root_path : "");
  const tab = $derived(
    project ? repoHomeTabs(project).find((t) => t.id === shownTab(repoHome.tab, project)) : undefined,
  );

  const headKey = $derived<ResourceKey>({ kind: "repo_head", root });
  const head = $derived.by(() => {
    const held = root ? resources.get(headKey)?.value : undefined;
    return held?.kind === "repo_head" ? held : null;
  });
  const setup = $derived.by(() => {
    const held = root ? resources.get(repoSetupKey(root))?.value : undefined;
    return held?.kind === "repo_setup" ? held : null;
  });

  $effect(() => {
    if (!root) return;
    const releaseHead = resources.show({ kind: "repo_head", root });
    const releaseSetup = resources.show(repoSetupKey(root));
    resources.send({ kind: "check_repo_setup", root, fresh: false }).catch((e) => {
      app.showToast("error", `Repo setup: ${errorText(e)}`);
    });
    return () => {
      releaseHead();
      releaseSetup();
    };
  });
</script>

<div class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-bg" data-testid="repo-home">
  {#if project && tab}
    <RepoHomeHeader {project} {head} {setup} />
    <div class="min-h-0 flex-1 overflow-auto p-6" role="tabpanel" aria-label={tab.label} data-testid="repo-home-panel-{tab.id}">
      {#if tab.component}
        {@const Content = tab.component}
        <Content {project} />
      {:else}
        <p class="m-0 text-[13px] text-muted">{tab.label} is not built yet.</p>
      {/if}
    </div>
  {:else}
    <p class="m-0 p-6 text-[13px] text-muted">This project is no longer in the sidebar. Press Esc to go back.</p>
  {/if}
</div>

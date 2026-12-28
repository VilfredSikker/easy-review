<script lang="ts">
  import { projectColorVar, projectMonogram, projectTileInk } from "$lib/sidebarModel";
  import { headLine, repoHomeTitle } from "$lib/repoHomeModel";
  import { setupRowDescription } from "$lib/repoSetup";
  import { themeByName } from "$lib/themes";
  import { sessionResource } from "$lib/stores/sessionResource.svelte";
  import type { Project } from "$lib/protocol/generated/Project";
  import type { RepoHead } from "$lib/protocol/generated/RepoHead";
  import type { RepoSetup } from "$lib/protocol/generated/RepoSetup";

  interface Props {
    project: Pick<Project, "name" | "remote" | "rootPath" | "remoteOnly">;
    head: RepoHead | null;
    setup: RepoSetup | null;
  }
  const { project, head, setup }: Props = $props();

  const theme = $derived(themeByName(sessionResource.theme));
  const line = $derived(headLine(head));
  const local = $derived(!project.remoteOnly && project.rootPath !== "");
</script>

<header
  class="flex min-w-0 shrink-0 flex-wrap items-center gap-x-4 gap-y-1 border-b border-line bg-surface px-6 py-3.5"
  data-testid="repo-home-header"
>
  <div class="flex min-w-0 flex-1 items-center gap-2.5">
    <span
      class="grid h-[22px] w-[22px] shrink-0 place-items-center rounded-md text-[11px] font-bold"
      style="background:{projectColorVar(project.name)};color:{projectTileInk(theme, project.name)}"
      aria-hidden="true">{projectMonogram(project.name)}</span
    >
    <h1 class="m-0 truncate text-[17px] font-semibold text-fg">{repoHomeTitle(project)}</h1>
    {#if line}<span class="shrink-0 font-mono text-[12px] text-fg-3" data-testid="repo-home-head">{line}</span>{/if}
  </div>
  {#if local}
    <span class="text-[13px] text-fg-3" data-testid="repo-home-setup">{setupRowDescription(setup)}</span>
  {/if}
  <p class="m-0 w-full text-[12px] text-muted">Everything here is stored in this repo's managed storage.</p>
</header>

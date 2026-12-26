<script lang="ts">
  import EmptyState from "$lib/components/EmptyState.svelte";
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { sidebarProjects, sidebarProjectsLoaded } from "$lib/sidebarReads";
  import { welcomeFillsWindow } from "$lib/welcomeVisibility";

  const fills = $derived(
    welcomeFillsWindow({
      loading: !sidebarProjectsLoaded(),
      projects: sidebarProjects(pageView.current).length,
      asked: app.showEmptyState,
    }),
  );
</script>

<EmptyState inShell={!fills} />

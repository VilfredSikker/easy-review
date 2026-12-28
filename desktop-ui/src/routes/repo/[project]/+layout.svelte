<script lang="ts">
  import type { Snippet } from "svelte";
  import { page } from "$app/state";
  import { getBackend } from "$lib/backend/backend";
  import { getNavigator } from "$lib/nav/navigator";
  import { routeIsFullScreen, type RepoPage } from "$lib/nav/routes";
  import { RepoHomeData, setRepoHome } from "$lib/repoHome/repoHomeData";
  import RepoHomeHeader from "$lib/components/repoHome/RepoHomeHeader.svelte";
  import RepoPageLinks from "$lib/components/repoHome/RepoPageLinks.svelte";

  const { children }: { children: Snippet } = $props();

  const nav = getNavigator();
  const home = setRepoHome(new RepoHomeData(getBackend(), () => page.params.project));
  const current = $derived.by(() => {
    const route = nav.current;
    return route?.to === "repo" ? route.page : undefined;
  });
  const full = $derived(routeIsFullScreen(nav.current));
  const linkTo = (to: RepoPage) => nav.href({ to: "repo", project: page.params.project ?? "", page: to });
</script>

<div class="flex min-h-0 min-w-0 flex-1 flex-col overflow-hidden bg-bg" data-testid="repo-home">
  {#if home.project}
    {#if !full}
      <RepoHomeHeader project={home.project} head={home.head} setup={home.setup} />
      <RepoPageLinks pages={home.pages} {current} href={linkTo} />
    {/if}
    {@render children()}
  {:else if home.missing}
    <p class="m-0 p-6 text-[13px] text-muted">This project is no longer in the sidebar. Press Esc to go back.</p>
  {:else}
    <p class="m-0 p-6 text-[13px] text-muted" data-testid="repo-home-loading">Loading the project list…</p>
  {/if}
</div>

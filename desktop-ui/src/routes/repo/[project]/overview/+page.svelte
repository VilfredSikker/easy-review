<script lang="ts">
  import { page } from "$app/state";
  import { getBackend } from "$lib/backend/backend";
  import { getNavigator } from "$lib/nav/navigator";
  import type { RepoPage } from "$lib/nav/routes";
  import { getRepoHome } from "$lib/repoHome/repoHomeData";
  import { OverviewActions } from "$lib/repoHome/overviewActions";
  import { OverviewData } from "$lib/repoHome/overviewData";
  import OverviewPage, { type OverviewLinks } from "$lib/components/repoHome/overview/OverviewPage.svelte";

  const backend = getBackend();
  const nav = getNavigator();
  const home = getRepoHome();
  const data = new OverviewData(backend, home);
  const actions = new OverviewActions({
    resources: backend.resources,
    project: () => home.project,
    go: (route) => nav.go(route),
  });

  const view = $derived(data.view);
  const to = (name: RepoPage, doc?: string) =>
    nav.href({ to: "repo", project: page.params.project ?? "", page: name, ...(doc ? { doc } : {}) });
  const links: OverviewLinks = $derived({
    knowledge: (doc?: string) => to("knowledge", doc),
    memory: to("memory"),
    analytics: to("analytics"),
    activity: to("activity"),
    setup: to("setup"),
  });
</script>

<OverviewPage
  {view}
  {links}
  onrefresh={(docId) => actions.refresh(docId)}
  ondecide={(action) => actions.decide(action)}
  onopenfinding={(row) => actions.openFinding(row)}
  onopenpr={(number) => actions.openPr(number)}
/>

<script lang="ts">
  import { page } from "$app/state";
  import { getBackend } from "$lib/backend/backend";
  import { getNavigator } from "$lib/nav/navigator";
  import { getRepoHome } from "$lib/repoHome/repoHomeData";
  import { OverviewActions } from "$lib/repoHome/overviewActions";
  import ArchitecturePage from "$lib/components/repoHome/architecture/ArchitecturePage.svelte";
  import { archRoute, archState, EMPTY_STATE, patched, replacesHistory, type Patch } from "$lib/components/repoHome/architecture/archState";
  import { ArchView } from "$lib/components/repoHome/architecture/archView.svelte";

  const backend = getBackend();
  const nav = getNavigator();
  const home = getRepoHome();
  const actions = new OverviewActions({ resources: backend.resources, project: () => home.project, go: (route) => nav.go(route) });
  const shown = $derived.by(() => {
    const route = nav.current;
    return route?.to === "repo" && route.page === "architecture" ? archState(route) : EMPTY_STATE;
  });
  const project = $derived(page.params.project ?? "");
  const view = new ArchView(
    backend,
    () => ({ remote: home.project?.remote ?? null, root: home.root }),
    () => ({ lens: shown.lens, pr: shown.pr }),
  );

  function change(patch: Patch) {
    void nav.go(archRoute(project, patched(shown, patch)), { replace: replacesHistory(patch), reset: false });
  }
</script>

<ArchitecturePage
  {view}
  state={shown}
  onchange={change}
  project={home.project}
  docHref={(doc) => nav.href({ to: "repo", project, page: "knowledge", doc })}
  draftHref={nav.href({ to: "repo", project, page: "knowledge" })}
  onopenpr={(number, file) => actions.openPr(number, file)}
/>

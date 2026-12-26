<script lang="ts">
  import { page } from "$app/state";
  import { getBackend } from "$lib/backend/backend";
  import { analyticsView, type AnalyticsView } from "$lib/components/overview/overviewAnalytics";
  import AnalyticsPage from "$lib/components/repoHome/analytics/AnalyticsPage.svelte";
  import { analyticsCsv, csvFileName } from "$lib/components/repoHome/analytics/analyticsCsv";
  import { rangeOf, type Range } from "$lib/components/repoHome/analytics/analyticsRange";
  import { downloadCsv } from "$lib/components/repoHome/analytics/downloadCsv";
  import { getNavigator } from "$lib/nav/navigator";
  import { getRepoHome } from "$lib/repoHome/repoHomeData";
  import { app } from "$lib/stores/app.svelte";

  const backend = getBackend();
  const nav = getNavigator();
  const home = getRepoHome();

  const range = $derived(rangeOf(page.url.searchParams.get("range")));
  const remote = $derived(home.project?.remote ?? null);
  const held = $derived(
    remote === null ? undefined : backend.resources.read({ kind: "analytics", remote, window_days: Number(range) })?.value,
  );
  const view = $derived(analyticsView(held?.kind === "analytics" ? held : null));

  function pick(next: Range) {
    void nav.go({ to: "repo", project: page.params.project ?? "", page: "analytics", range: next }, { replace: true });
  }

  function exportCsv(shown: AnalyticsView) {
    if (remote === null) return;
    const name = csvFileName(remote, range);
    downloadCsv(name, analyticsCsv(shown, { repo: remote, days: range }));
    app.showToast("success", `Exporting ${name} to Downloads`);
  }
</script>

<AnalyticsPage {range} {view} needsRemote={remote === null} onrange={pick} onexport={exportCsv} />

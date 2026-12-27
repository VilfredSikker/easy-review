<script lang="ts">
  import { page } from "$app/state";
  import { getBackend } from "$lib/backend/backend";
  import { getNavigator } from "$lib/nav/navigator";
  import { getRepoHome } from "$lib/repoHome/repoHomeData";
  import ActivityPage from "$lib/components/repoHome/activity/ActivityPage.svelte";
  import { areaFilter, triggerFilter, type AreaFilter, type TriggerFilter } from "$lib/components/repoHome/activity/activityModel";
  import { ActivityReader } from "$lib/components/repoHome/activity/activityReader";

  const home = getRepoHome();
  const nav = getNavigator();
  const data = new ActivityReader(getBackend(), () => home.project?.remote ?? "");

  const trigger = $derived(triggerFilter(page.url.searchParams.get("trigger")));
  const area = $derived(areaFilter(page.url.searchParams.get("area")));
  const run = $derived(page.url.searchParams.get("run"));

  function show(next: { trigger?: TriggerFilter; area?: AreaFilter; run?: string | null }) {
    const chosen = { trigger, area, run, ...next };
    void nav.go(
      {
        to: "repo",
        project: page.params.project ?? "",
        page: "activity",
        ...(chosen.trigger === "all" ? {} : { trigger: chosen.trigger }),
        ...(chosen.area === "everything" ? {} : { area: chosen.area }),
        ...(chosen.run ? { run: chosen.run } : {}),
      },
      { replace: true },
    );
  }
</script>

<ActivityPage
  {data}
  hasRemote={home.project?.remote != null}
  {trigger}
  {area}
  {run}
  onfilter={(nextTrigger, nextArea) => show({ trigger: nextTrigger, area: nextArea })}
  onselect={(runId) => show({ run: runId })}
/>

<script lang="ts">
  import type { Attachment } from "svelte/attachments";
  import type { TabKey } from "$lib/protocol/generated/TabKey";
  import { getNavigator } from "$lib/nav/navigator";
  import { getTabData } from "$lib/pages/tabData";
  import { tourPageState } from "$lib/pages/tourPage";
  import { getDiffLists } from "$lib/diffList/diffLists.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { sessionResource } from "$lib/stores/sessionResource.svelte";
  import TourEmptyState from "$lib/components/TourEmptyState.svelte";

  const nav = getNavigator();
  const tab = getTabData();
  const lists = getDiffLists();

  const tourState = $derived(tourPageState(pageView.current, sessionResource.features));
  const pillar = $derived.by(() => {
    const route = nav.current;
    return route?.to === "tour" ? (route.pillar ?? null) : null;
  });
  const diffHref = $derived(tab.key === null ? undefined : nav.href({ to: "diff", tab: tab.key }));
  const settingsHref = $derived(nav.href({ to: "settings", section: "terminal" }));

  function toPillar(id: string | null, key: TabKey | null, ready: boolean): Attachment {
    return () => {
      if (id !== null && key !== null && ready) lists.list("tour").scroll.aimAtPillar(key, id);
    };
  }
</script>

{#if tourState === "off" || tourState === "source" || tourState === "empty"}
  <div class="[grid-area:1/1] flex min-w-0 min-h-0 bg-bg" data-testid="tour-page-state">
    <TourEmptyState kind={tourState} {diffHref} {settingsHref} />
  </div>
{:else}
  <div class="hidden" {@attach toPillar(pillar, tab.key, tourState === "ready")}></div>
{/if}

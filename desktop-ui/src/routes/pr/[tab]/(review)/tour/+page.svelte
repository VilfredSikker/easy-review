<script lang="ts">
  import { tick } from "svelte";
  import type { Attachment } from "svelte/attachments";
  import { getNavigator } from "$lib/nav/navigator";
  import { getTabData } from "$lib/pages/tabData";
  import { tourPageState } from "$lib/pages/tourPage";
  import { getDiffLists } from "$lib/diffList/diffLists.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { sessionResource } from "$lib/stores/sessionResource.svelte";
  import TourEmptyState from "$lib/components/TourEmptyState.svelte";

  const PILLAR_TRIES = 8;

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

  function frame(): Promise<void> {
    return new Promise((done) => requestAnimationFrame(() => done()));
  }

  function toPillar(id: string | null, ready: boolean): Attachment {
    return () => {
      if (id === null || !ready) return;
      const run = { stopped: false };
      void (async () => {
        await tick();
        for (let i = 0; i < PILLAR_TRIES && !run.stopped; i++) {
          if (lists.list("tour").nav.scrollToPillar(id)) return;
          await frame();
        }
      })();
      return () => {
        run.stopped = true;
      };
    };
  }
</script>

{#if tourState === "off" || tourState === "source" || tourState === "empty"}
  <div class="[grid-area:1/1] flex min-w-0 min-h-0 bg-bg" data-testid="tour-page-state">
    <TourEmptyState kind={tourState} {diffHref} {settingsHref} />
  </div>
{:else}
  <div class="hidden" {@attach toPillar(pillar, tourState === "ready")}></div>
{/if}

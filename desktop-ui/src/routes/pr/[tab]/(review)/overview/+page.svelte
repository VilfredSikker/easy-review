<script lang="ts">
  import type { Snapshot } from "@sveltejs/kit";
  import type { Attachment } from "svelte/attachments";
  import { getBackend } from "$lib/backend/backend";
  import { getDiffLists } from "$lib/diffList/diffLists.svelte";
  import type { TabKey } from "$lib/protocol/generated/TabKey";
  import { getNavigator, heldTabs } from "$lib/nav/navigator";
  import { tabIdentity } from "$lib/nav/tabIdentity";
  import { getScrollMemory, scrollMemoryKey } from "$lib/nav/scrollMemory";
  import { scrollSnapshot } from "$lib/nav/scrollSnapshot";
  import { getTabData } from "$lib/pages/tabData";
  import { scrollToOverviewSection } from "$lib/components/overview/overviewNav";
  import { overviewSectionOf, type OverviewSection } from "$lib/components/overview/overviewSection";
  import OverviewView from "$lib/components/overview/OverviewView.svelte";

  const backend = getBackend();
  const nav = getNavigator();
  const tab = getTabData();
  const memory = getScrollMemory();
  const tourScroll = getDiffLists().list("tour").scroll;
  let scroller: HTMLElement | null = null;

  const memoryKey = $derived.by(() => {
    const row = heldTabs(backend.resources)?.tabs.find((shown) => shown.key === tab.key);
    return row ? scrollMemoryKey(tabIdentity(row), "overview") : null;
  });
  const section = $derived.by(() => {
    const route = nav.current;
    return route?.to === "overview" ? overviewSectionOf(route.section) : null;
  });

  function keepScroll(key: string | null, target: OverviewSection | null): Attachment<HTMLElement> {
    return (el) => {
      scroller = el;
      const stop = memory.keep(el, key, target === null);
      if (target !== null) void scrollToOverviewSection(target);
      return stop;
    };
  }

  function forgetPillar(key: TabKey | null): Attachment {
    return () => {
      if (key !== null) tourScroll.forgetPillar(key);
    };
  }

  export const snapshot: Snapshot<number> = scrollSnapshot(() => scroller);
</script>

<div class="[grid-area:1/1] flex min-w-0 min-h-0" data-testid="review-layer-overview">
  <div class="hidden" {@attach forgetPillar(tab.key)}></div>
  <OverviewView scroll={keepScroll(memoryKey, section)} />
</div>

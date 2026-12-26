<script lang="ts">
  import { onDestroy, type Snippet } from "svelte";
  import { page } from "$app/state";
  import { getBackend } from "$lib/backend/backend";
  import { getNavigator } from "$lib/nav/navigator";
  import { isReviewPage } from "$lib/nav/routes";
  import { TabData, setTabData } from "$lib/pages/tabData";
  import { getShellSlots } from "$lib/components/shell/shellSlots.svelte";
  import { browser } from "$lib/stores/browser.svelte";
  import { app } from "$lib/stores/app.svelte";
  import ReviewArea from "$lib/components/shell/ReviewArea.svelte";
  import StaleBanner from "$lib/components/shell/StaleBanner.svelte";
  import LocalBranchBanner from "$lib/components/shell/LocalBranchBanner.svelte";
  import RightPanelHost from "$lib/components/shell/RightPanelHost.svelte";

  const { children }: { children: Snippet } = $props();

  const backend = getBackend();
  const nav = getNavigator();
  const tabParam = () => (page.params.tab && /^\d+$/.test(page.params.tab) ? Number(page.params.tab) : null);
  const tabData = setTabData(
    new TabData({
      tab: tabParam,
      resources: backend.resources,
      onTourPage: (tab) => {
        const route = nav.current;
        return route?.to === "tour" && route.tab === tab;
      },
      toasts: { error: (text) => app.showToast("error", text) },
    }),
  );

  const route = $derived(nav.current);
  const onReviewPage = $derived(route !== null && isReviewPage(route.to));
  const showRightPanel = $derived(
    (route?.to === "diff" || route?.to === "tour") && browser.layout !== "fullscreen",
  );

  const releaseSlots = getShellSlots().fill({ banners, aside });

  onDestroy(() => {
    releaseSlots();
    tabData.stop();
  });
</script>

{#snippet banners()}
  {#if onReviewPage}
    <StaleBanner />
    <LocalBranchBanner />
  {/if}
{/snippet}

{#snippet aside()}
  {#if showRightPanel}
    <RightPanelHost />
  {/if}
{/snippet}

<div class="contents" data-testid="tab-layout" data-tab={tabData.key}>
  <ReviewArea />
  {@render children()}
</div>

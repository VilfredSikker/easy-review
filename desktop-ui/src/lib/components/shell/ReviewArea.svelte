<script lang="ts">
  import { pageView } from "$lib/stores/pageView.svelte";
  import { layoutPanels } from "$lib/stores/layoutPanels.svelte";
  import { reviewPage } from "$lib/stores/reviewPage.svelte";
  import { getNavigator } from "$lib/nav/navigator";
  import { isReviewPage } from "$lib/nav/routes";
  import { getDiffLists } from "$lib/diffList/diffLists.svelte";
  import DiffList from "$lib/diffList/DiffList.svelte";
  import { hiddenLayerStyle, tourTreeStyle } from "$lib/reviewLayerStyle";
  import FileTree from "$lib/components/FileTree.svelte";
  import DiffView from "$lib/components/DiffView.svelte";
  import TourEmptyState from "$lib/components/TourEmptyState.svelte";

  const nav = getNavigator();
  const diffLists = getDiffLists();
  const shownPage = $derived.by(() => {
    const route = nav.current;
    return route && isReviewPage(route.to) ? route.to : "diff";
  });
  const reviewLayers = $derived(reviewPage.layers(shownPage));
  $effect(() => {
    if (reviewLayers.diff !== "shown") diffLists.list("diff").highlight.closePopover();
  });
  const inTour = $derived(pageView.current?.mode === "tour");
  const tourMissing = $derived(inTour && !(pageView.current?.tour?.available ?? false));
  const hidden = $derived(reviewLayers.diff === "hidden");
</script>

<!-- ADR 0116 -->
<div
  class="[grid-area:1/1] flex min-w-0 min-h-0"
  style={hiddenLayerStyle(hidden)}
  inert={hidden}
  aria-hidden={hidden}
  data-testid="review-layer-diff"
>
  <DiffList name="diff">
    <div style={tourTreeStyle(inTour)} inert={inTour} data-testid="tree-slot">
      <FileTree collapsed={!layoutPanels.tree} />
    </div>
    {#if tourMissing}
      <TourEmptyState />
    {:else}
      <DiffView />
    {/if}
  </DiffList>
</div>
{#if reviewLayers.waiting}
  <div class="[grid-area:1/1] min-w-0 min-h-0 bg-bg" aria-busy="true" data-testid="review-layer-waiting"></div>
{/if}

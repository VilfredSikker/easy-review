<script lang="ts">
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { layoutPanels } from "$lib/stores/layoutPanels.svelte";
  import { reviewPage } from "$lib/stores/reviewPage.svelte";
  import { getDiffLists } from "$lib/diffList/diffLists.svelte";
  import DiffList from "$lib/diffList/DiffList.svelte";
  import { isReviewMainView } from "$lib/stores/reviewPageModel";
  import { hiddenLayerStyle, tourTreeStyle } from "$lib/reviewLayerStyle";
  import FileTree from "$lib/components/FileTree.svelte";
  import DiffView from "$lib/components/DiffView.svelte";
  import TourEmptyState from "$lib/components/TourEmptyState.svelte";
  import OverviewView from "$lib/components/overview/OverviewView.svelte";
  import AgentOutputView from "$lib/components/AgentOutputView.svelte";
  import ExportReviewView from "$lib/components/ExportReviewView.svelte";
  import LogView from "$lib/components/LogView.svelte";

  const diffLists = getDiffLists();
  const isReviewView = $derived(isReviewMainView(app.mainView));
  const reviewLayers = $derived(reviewPage.layers);
  $effect(() => {
    if (app.mainView === "overview") reviewPage.noteOverviewShown();
  });
  $effect(() => {
    if (reviewLayers.diff !== "shown") diffLists.list("diff").highlight.closePopover();
  });
  const inTour = $derived(pageView.current?.mode === "tour");
  const tourMissing = $derived(inTour && !(pageView.current?.tour?.available ?? false));
</script>

{#if isReviewView}
  <!-- ADR 0116 -->
  <div class="grid flex-1 min-w-0 min-h-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)]">
    {#if reviewLayers.diff !== "absent"}
      {@const hidden = reviewLayers.diff === "hidden"}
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
    {/if}
    {#if reviewLayers.waiting}
      <div class="[grid-area:1/1] min-w-0 min-h-0 bg-bg" aria-busy="true" data-testid="review-layer-waiting"></div>
    {/if}
    {#if reviewLayers.overview !== "absent"}
      {@const hidden = reviewLayers.overview === "hidden"}
      <div
        class="[grid-area:1/1] flex min-w-0 min-h-0"
        style={hiddenLayerStyle(hidden)}
        inert={hidden}
        aria-hidden={hidden}
        data-testid="review-layer-overview"
      >
        <OverviewView />
      </div>
    {/if}
  </div>
{:else if app.mainView === "agent-output"}
  <AgentOutputView />
{:else if app.mainView === "log"}
  <LogView />
{:else if app.mainView === "export-review"}
  <ExportReviewView />
{/if}

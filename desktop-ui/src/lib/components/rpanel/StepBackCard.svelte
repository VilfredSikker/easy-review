<script lang="ts">
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { reviewScopeFromMode } from "$lib/reviewScope";
  import Button from "$lib/components/ui/Button.svelte";
  import type { StepBackCard } from "$lib/types";
  import { stepBackView } from "./findingsPanel";

  let { card }: { card: StepBackCard } = $props();

  const view = $derived(stepBackView(card));
  const reviewScope = $derived(reviewScopeFromMode(pageView.current?.mode));

  function reviewEverything() {
    const erDir = pageView.current?.review_bucket_er_dir;
    if (!reviewScope || !erDir) return;
    void app.cmd("start_review_flow", { scope: reviewScope, erDir, full: true });
  }
</script>

<div class="grid gap-1.5 rounded-[6px] border border-warning/30 bg-warning/10 px-2.5 py-2" data-testid="step-back-card">
  <b class="text-[12.5px] font-semibold text-warning">{view.title}</b>
  <p class="m-0 text-[11.5px] text-fg-2">{view.body}</p>
  {#if view.patterns.length > 0}
    <ul class="m-0 pl-4 text-[11.5px] text-fg">
      {#each view.patterns as pattern (pattern)}
        <li>{pattern}</li>
      {/each}
    </ul>
  {/if}
  <div>
    <Button size="sm" variant="secondary" disabled={!reviewScope} onclick={reviewEverything}>{view.action}</Button>
  </div>
</div>

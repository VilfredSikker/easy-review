<script lang="ts">
  import type { Snippet } from "svelte";
  import ReviewArea from "$lib/components/shell/ReviewArea.svelte";

  const { children }: { children: Snippet } = $props();
</script>

<div class="grid flex-1 min-w-0 min-h-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)]" data-testid="review-layout">
  <ReviewArea />
  {@render children()}
</div>

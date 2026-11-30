<script lang="ts">
  import type { ComponentProps } from "svelte";
  import TourRail from "$lib/components/TourRail.svelte";

  const props: ComponentProps<typeof TourRail> = $props();
</script>

<div class="split">
  <TourRail {...props} />
  <div class="column"></div>
</div>

<style>
  .split {
    display: flex;
    height: 100vh;
    min-height: 0;
    background: var(--color-bg);
  }
  .column {
    flex: 1;
    min-width: 0;
  }
  @media (max-width: 880px) {
    .split {
      flex-direction: column;
    }
  }
</style>

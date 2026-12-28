<script lang="ts">
  import { insideSummary, type InsideView } from "./archInside";
  import { BUTTON } from "./archStyle";

  interface Props {
    view: InsideView;
    onleave: () => void;
  }
  const { view, onleave }: Props = $props();
</script>

<div class="flex flex-col gap-3.5" data-testid="arch-inside-panel">
  <div class="flex flex-col gap-1">
    <h2 class="m-0 text-[16px] font-semibold text-fg">Inside {view.label}</h2>
    <span class="text-[12px] text-fg-3" data-testid="arch-inside-summary">{insideSummary(view)}</span>
    {#if view.folder}<span class="font-mono text-[11.5px] text-fg-3">{view.folder}</span>{/if}
  </div>
  <p class="m-0 text-[12.5px] text-fg-3">
    The parts around it are drawn dashed: above when they call in, below when it calls out. Click one to go back to the whole map with it selected.
  </p>
  <div><button type="button" class={BUTTON} onclick={onleave} data-testid="arch-inside-leave">Back to all parts</button></div>
</div>

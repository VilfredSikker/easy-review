<script lang="ts">
  import Pill from "$lib/components/ui/Pill.svelte";
  import type { ArchMap } from "$lib/protocol/generated/ArchMap";
  import { BUTTON } from "./archStyle";
  import { DOC_PILL, DOC_STATES, docCounts, staleDocs } from "./archText";

  interface Props {
    map: ArchMap;
    onrefresh: (docIds: string[]) => Promise<void>;
  }
  const { map, onrefresh }: Props = $props();

  const counts = $derived(docCounts(map.parts));
  const stale = $derived(staleDocs(map.parts));
  const shown = $derived(DOC_STATES.filter((state) => state !== "unknown" || counts.unknown > 0));
  let busy = $state(false);

  async function refresh() {
    busy = true;
    try {
      await onrefresh(stale);
    } finally {
      busy = false;
    }
  }
</script>

<div class="flex flex-col gap-3.5" data-testid="arch-docs-panel">
  <div class="flex flex-col gap-1">
    <h2 class="m-0 text-[16px] font-semibold text-fg">Doc freshness</h2>
    <span class="text-[12px] text-fg-3">Each part's knowledge doc, by how far its files moved since the doc was checked.</span>
  </div>
  <div class="-mx-1.5 flex flex-col">
    {#each shown as state (state)}
      <div class="flex items-baseline gap-2 px-1.5 py-[3px] text-[12.5px]" data-testid="arch-docs-count" data-state={state}>
        <Pill sans tone={DOC_PILL[state].tone}>{DOC_PILL[state].text}</Pill>
        <span class="ml-auto font-mono text-[11.5px] text-muted">{counts[state]}</span>
      </div>
    {/each}
  </div>
  <div>
    <button type="button" class={BUTTON} disabled={busy || stale.length === 0} onclick={refresh} data-testid="arch-docs-refresh">Refresh out-of-date docs</button>
  </div>
</div>

<script lang="ts">
  import type { ArchCompare } from "$lib/protocol/generated/ArchCompare";
  import type { ArchEdge } from "$lib/protocol/generated/ArchEdge";
  import type { ArchMap } from "$lib/protocol/generated/ArchMap";
  import { labelsOf } from "./archText";

  interface Props {
    map: ArchMap;
    compare: ArchCompare;
  }
  const { map, compare }: Props = $props();

  const edgeText = (edge: ArchEdge) => labelsOf([edge.from, edge.to], map).join(" → ");
  const rows = $derived(
    [
      { label: "Parts new since then", items: labelsOf(compare.partsAdded, map) },
      { label: "Parts gone since then", items: compare.partsRemoved },
      { label: "Parts that moved layer", items: compare.layerMoves.map((move) => `${labelsOf([move.part], map)[0]}: ${move.from} → ${move.to}`) },
      { label: "New part edges", items: compare.newEdges.map(edgeText) },
      { label: "Gone part edges", items: compare.goneEdges.map(edgeText) },
      { label: "New port bypasses", items: compare.newBypasses.map(edgeText) },
      { label: "Gone port bypasses", items: compare.goneBypasses.map(edgeText) },
    ].filter((row) => row.items.length > 0),
  );
</script>

<div class="flex flex-col gap-1.5 border-t border-line pt-3 text-[12px]" data-testid="arch-compare">
  <span class="font-medium text-fg">Main against {compare.otherRef} at {compare.otherCommit.slice(0, 7)}</span>
  {#if rows.length === 0}
    <span class="text-fg-3">The parts and their edges are the same.</span>
  {:else}
    {#each rows as row (row.label)}
      <span class="text-fg-2"><span class="text-fg-3">{row.label}:</span> {row.items.join(", ")}</span>
    {/each}
  {/if}
</div>

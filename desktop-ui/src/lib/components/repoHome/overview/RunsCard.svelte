<script lang="ts">
  import Pill from "$lib/components/ui/Pill.svelte";
  import type { RunLine } from "$lib/repoHome/overviewModel";
  import SectionCard from "./SectionCard.svelte";

  const { runs }: { runs: RunLine[] | null } = $props();
</script>

<SectionCard title="AI runs" name="runs" note="Running now, and finished while you were here">
  {#if !runs}
    <p class="m-0 text-[12.5px] text-fg-3">Loading runs…</p>
  {:else}
    <ul class="m-0 flex list-none flex-col gap-2 p-0 text-[13px]">
      {#each runs as run (run.id)}
        <li class="flex items-baseline gap-2" data-testid="overview-run">
          <span class="min-w-0 flex-1 truncate text-fg">{run.label} <span class="text-fg-3">{run.target}</span></span>
          <Pill tone={run.tone}>{run.state}</Pill>
          <span class="w-20 shrink-0 text-right font-mono text-[11.5px] text-fg-3">{run.cost}</span>
        </li>
      {:else}
        <li class="text-[12.5px] text-fg-3">No runs for this repository right now.</li>
      {/each}
    </ul>
  {/if}
</SectionCard>

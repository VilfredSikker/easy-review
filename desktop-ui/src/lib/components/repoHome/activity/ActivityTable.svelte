<script lang="ts">
  import DataTable, { type Column } from "$lib/components/ui/DataTable.svelte";
  import type { ActivityRow } from "$lib/protocol/generated/ActivityRow";
  import { AREA_LABELS, RESULTS, changeText, runOf, timeOfDay, triggerText } from "./activityModel";

  interface Props {
    rows: ActivityRow[];
    selected: string | null;
    onselect: (runId: string) => void;
  }

  const { rows, selected, onselect }: Props = $props();

  const columns: Column<ActivityRow>[] = $derived([
    { label: "Time", value: (row) => timeOfDay(row.at) },
    { label: "What changed", value: (row) => changeText(row).title, cell: what },
    { label: "Triggered by", value: (row) => triggerText(row.trigger) },
    { label: "Result", value: (row) => RESULTS[row.result].label, cell: result },
  ]);
</script>

{#snippet what(row: ActivityRow)}
  {@const text = changeText(row)}
  {@const run = runOf(row)}
  <div class="flex flex-col gap-0.5">
    {#if run}
      <button
        type="button"
        class="self-start text-left text-[12px] text-fg underline decoration-dotted underline-offset-2 aria-pressed:text-accent"
        aria-pressed={selected === run}
        onclick={() => onselect(run)}
      >{text.title}</button>
    {:else}
      <span class="text-fg">{text.title}</span>
    {/if}
    {#if text.detail}<span class="font-mono text-[11px] text-fg-3">{text.detail}</span>{/if}
    <span class="text-[11px] text-fg-3">{AREA_LABELS[row.area]}</span>
  </div>
{/snippet}

{#snippet result(row: ActivityRow)}
  <span class="font-medium {RESULTS[row.result].tone}" data-result={row.result}>{RESULTS[row.result].label}</span>
{/snippet}

<DataTable {columns} {rows} rowKey={(row) => row.id} />

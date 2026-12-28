<script lang="ts">
  import DataTable, { type Column } from "$lib/components/ui/DataTable.svelte";
  import type { SetupRunStep } from "$lib/protocol/generated/SetupRunStep";
  import type { SetupRunSummary } from "$lib/protocol/generated/SetupRunSummary";
  import { duration, READ_AGAIN, RESULTS, runLine, stepLabel, stepSource, wroteLine } from "./setupModel";

  interface Props {
    run: SetupRunSummary | null;
    architectureHref: string;
    running: boolean;
    onreadagain: () => void;
  }

  const { run, architectureHref, running, onreadagain }: Props = $props();

  const columns: Column<SetupRunStep>[] = [
    { label: "Step", value: (row) => stepLabel(row.step), cell: stepCell },
    { label: "What it wrote", value: wroteLine, cell: wroteCell },
    { label: "Took", value: (row) => duration(row.tookMs), numeric: true },
    { label: "Result", value: (row) => RESULTS[row.result].label, cell: resultCell },
  ];
</script>

{#snippet stepCell(row: SetupRunStep)}
  <span class="block font-medium text-fg">{stepLabel(row.step)}</span>
  <span class="block text-[11px] text-muted">{stepSource(row)}</span>
{/snippet}

{#snippet wroteCell(row: SetupRunStep)}
  {#if row.note}
    <span class="block text-warning" data-testid="setup-step-note">{row.note}</span>
  {:else}
    <span class="block">{wroteLine(row)}</span>
  {/if}
  {#if row.action === READ_AGAIN}
    <button type="button" class="text-[11px] text-accent disabled:text-muted" disabled={running} onclick={onreadagain}>
      Read again
    </button>
  {:else if row.action}
    <a class="text-[11px] text-accent" href={architectureHref}>{row.action}</a>
  {/if}
{/snippet}

{#snippet resultCell(row: SetupRunStep)}
  <span class="font-medium {RESULTS[row.result].tone}">{RESULTS[row.result].label}</span>
{/snippet}

<section class="grid gap-3 rounded-[10px] border border-line bg-surface px-5 py-4" aria-label="Last run">
  <div class="flex flex-wrap items-baseline justify-between gap-2">
    <h2 class="m-0 text-[15px] font-semibold text-fg">Last run</h2>
    {#if run}<span class="text-[12px] text-fg-3" data-testid="setup-run-line">{runLine(run)}</span>{/if}
  </div>
  {#if run}
    <DataTable {columns} rows={run.steps} rowKey={(row) => row.step} />
    <p class="m-0 text-[12px] leading-relaxed text-muted">
      Running setup again replaces only what setup wrote. Your docs, your memory entries and entries you kept from
      agents stay as they are.
    </p>
  {:else}
    <p class="m-0 text-[13px] text-muted">No setup run is recorded for this repository.</p>
  {/if}
</section>

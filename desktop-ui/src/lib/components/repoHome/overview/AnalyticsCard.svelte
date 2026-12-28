<script lang="ts">
  import DataTable, { type Column } from "$lib/components/ui/DataTable.svelte";
  import type { AnalyticsCardView } from "$lib/repoHome/overviewModel";
  import SectionCard from "./SectionCard.svelte";

  const { view, href }: { view: AnalyticsCardView | null; href: string } = $props();

  type Flow = AnalyticsCardView["flows"][number];
  const columns: Column<Flow>[] = [
    { label: "Flow", value: (row) => row.flow },
    { label: "Reviews", value: (row) => row.reviews, numeric: true },
    { label: "Findings kept", value: (row) => row.kept, numeric: true },
    { label: "Time to decide", value: (row) => row.timeToDecide, numeric: true },
  ];
</script>

<SectionCard title="Last 30 days" name="analytics" note="Local runs only" link={{ href, label: "All analytics" }}>
  {#if !view}
    <p class="m-0 text-[12.5px] text-fg-3">Loading review analytics…</p>
  {:else}
    <DataTable {columns} rows={view.flows} rowKey={(row) => row.flow} empty="No completed reviews yet" />
    {#if view.mostDismissed}
      <p class="m-0 text-[13px] text-fg-3">
        Most dismissed: <span class="text-fg">{view.mostDismissed.category}</span> ({view.mostDismissed.dismissed})
      </p>
    {/if}
  {/if}
</SectionCard>

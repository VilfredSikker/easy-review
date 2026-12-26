<script lang="ts">
  import type { AnalyticsView } from "$lib/components/overview/overviewAnalytics";
  import Button from "$lib/components/ui/Button.svelte";
  import Card from "$lib/components/ui/Card.svelte";
  import DataTable, { type Column } from "$lib/components/ui/DataTable.svelte";
  import FilterChips from "$lib/components/ui/FilterChips.svelte";
  import SectionLabel from "$lib/components/ui/SectionLabel.svelte";
  import { RANGES, type Range } from "./analyticsRange";

  interface Props {
    range: Range;
    view: AnalyticsView | null;
    needsRemote?: boolean;
    onrange: (range: Range) => void;
    onexport: (view: AnalyticsView) => void;
  }

  const { range, view, needsRemote = false, onrange, onexport }: Props = $props();

  type Flow = AnalyticsView["flows"][number];
  type Kind = AnalyticsView["kinds"][number];
  type Part = AnalyticsView["parts"][number];
  type Memory = AnalyticsView["memory"][number];
  type Finding = AnalyticsView["findings"][number];
  type Depth = AnalyticsView["depths"][number];
  type Category = AnalyticsView["categories"][number];

  const FLOW_COLUMNS: Column<Flow>[] = [
    { label: "Flow", value: (row) => row.flow },
    { label: "Reviews", value: (row) => row.reviews, numeric: true },
    { label: "Findings", value: (row) => row.findings, numeric: true },
    { label: "Kept", value: (row) => row.kept, numeric: true },
    { label: "Dismissed", value: (row) => row.dismissed, numeric: true },
    { label: "Time to decide", value: (row) => row.timeToDecide, numeric: true },
    { label: "Wall time", value: (row) => row.wallTime, numeric: true },
  ];
  const KIND_COLUMNS: Column<Kind>[] = [
    { label: "Kind of finding", value: (row) => row.category },
    { label: "Raised", value: (row) => row.raised, numeric: true },
    { label: "Kept", value: (row) => row.kept, numeric: true },
    { label: "Top dismissal reason", value: (row) => row.reason },
  ];
  const PART_COLUMNS: Column<Part>[] = [
    { label: "Part", value: (row) => row.label },
    { label: "PRs", value: (row) => row.prs, numeric: true },
    { label: "Findings", value: (row) => row.findings, numeric: true },
    { label: "Kept", value: (row) => row.kept, numeric: true },
    { label: "Dismissed", value: (row) => row.dismissed, numeric: true },
  ];
  const MEMORY_COLUMNS: Column<Memory>[] = [
    { label: "Measure", value: (row) => row.measure },
    { label: "Value", value: (row) => row.value, numeric: true },
  ];
  const FINDING_COLUMNS: Column<Finding>[] = [
    { label: "Decision", value: (row) => row.label },
    { label: "Count", value: (row) => row.count, numeric: true },
  ];
  const DEPTH_COLUMNS: Column<Depth>[] = [
    { label: "Depth", value: (row) => row.depth },
    { label: "Reviews", value: (row) => row.reviews, numeric: true },
  ];
  const CATEGORY_COLUMNS: Column<Category>[] = [
    { label: "Category", value: (row) => row.category },
    { label: "Dismissed", value: (row) => row.dismissed, numeric: true },
    { label: "Decided", value: (row) => row.decided, numeric: true },
  ];

  const options = RANGES.map((value) => ({ value, label: `Last ${value} days` }));
</script>

{#snippet panel<Row>(title: string, columns: Column<Row>[], rows: Row[], rowKey: (row: Row) => string, empty?: string)}
  <Card class="min-w-0 overflow-x-auto">
    <h2 class="m-0 mb-2"><SectionLabel>{title}</SectionLabel></h2>
    <DataTable {columns} {rows} {rowKey} {empty} />
  </Card>
{/snippet}

<div class="min-h-0 flex-1 overflow-auto p-6" role="tabpanel" aria-label="Analytics" data-testid="repo-home-panel-analytics">
  {#if needsRemote}
    <p class="m-0 text-[13px] text-muted">Analytics needs a project with a remote.</p>
  {:else}
    <div class="flex flex-col gap-5">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <FilterChips {options} value={range} ariaLabel="Range" onchange={onrange} />
        <div class="flex flex-wrap items-center gap-3">
          <span class="text-[12px] text-fg-3">Counted from this repo's review history on this machine</span>
          <Button size="sm" disabled={view === null} onclick={() => view && onexport(view)}>Export CSV</Button>
        </div>
      </div>

      {#if view}
        {#if view.unreadable > 0}
          <p class="m-0 text-[12px] text-warning" data-testid="analytics-unreadable">
            {view.unreadable} unreadable bucket{view.unreadable === 1 ? " is" : "s are"} left out
          </p>
        {/if}
        {@render panel("By flow", FLOW_COLUMNS, view.flows, (row: Flow) => row.flow, "No completed reviews in this range")}
        <div class="grid gap-5 lg:grid-cols-2">
          {@render panel("By kind of finding", KIND_COLUMNS, view.kinds, (row: Kind) => row.category, "No findings raised in this range")}
          {@render panel("By part", PART_COLUMNS, view.parts, (row: Part) => row.part, "No findings mapped to a part of the architecture map")}
          {@render panel("How findings ended", FINDING_COLUMNS, view.findings, (row: Finding) => row.label)}
          {@render panel("Reviews by depth", DEPTH_COLUMNS, view.depths, (row: Depth) => row.depth, "No completed reviews in this range")}
          {@render panel("Most often dismissed", CATEGORY_COLUMNS, view.categories, (row: Category) => row.category, "No dismissed findings in this range")}
          {@render panel("Is memory helping?", MEMORY_COLUMNS, view.memory, (row: Memory) => row.measure)}
        </div>
      {:else}
        <p class="m-0 text-[13px] text-muted">Loading review analytics…</p>
      {/if}
    </div>
  {/if}
</div>

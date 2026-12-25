<script lang="ts">
  import Card from "$lib/components/ui/Card.svelte";
  import DataTable, { type Column } from "$lib/components/ui/DataTable.svelte";
  import SectionLabel from "$lib/components/ui/SectionLabel.svelte";
  import { resources } from "$lib/stores/resourceStore";
  import { tabsResource } from "$lib/stores/tabsResource.svelte";
  import OverviewSection from "./OverviewSection.svelte";
  import { analyticsView, type AnalyticsView } from "./overviewAnalytics";

  const LABEL = "m-0 mb-1.5 text-[11px] font-medium uppercase tracking-[.06em] text-fg-3";

  const remote = $derived(tabsResource.activeTab?.remote ?? null);
  const key = $derived(remote === null ? null : { kind: "analytics" as const, remote });
  const held = $derived(key === null ? undefined : resources.get(key)?.value);
  const analytics = $derived(held?.kind === "analytics" ? held : null);
  const view = $derived(analyticsView(analytics));

  type Flow = AnalyticsView["flows"][number];
  type Finding = AnalyticsView["findings"][number];
  type Category = AnalyticsView["categories"][number];
  type Depth = AnalyticsView["depths"][number];
  type Kind = AnalyticsView["kinds"][number];
  interface Measure {
    measure: string;
    value: string | number;
  }

  const FLOW_COLUMNS: Column<Flow>[] = [
    { label: "Flow", value: (row) => row.flow },
    { label: "Reviews", value: (row) => row.reviews, numeric: true },
    { label: "Findings", value: (row) => row.findings, numeric: true },
    { label: "Kept", value: (row) => row.kept, numeric: true },
    { label: "Dismissed", value: (row) => row.dismissed, numeric: true },
    { label: "Time to decide", value: (row) => row.timeToDecide, numeric: true },
    { label: "Wall time", value: (row) => row.wallTime, numeric: true },
  ];
  const DEPTH_COLUMNS: Column<Depth>[] = [
    { label: "Depth", value: (row) => row.depth },
    { label: "Reviews", value: (row) => row.reviews, numeric: true },
  ];
  const KIND_COLUMNS: Column<Kind>[] = [
    { label: "Kind of finding", value: (row) => row.category },
    { label: "Raised", value: (row) => row.raised, numeric: true },
    { label: "Kept", value: (row) => row.kept, numeric: true },
    { label: "Top dismissal reason", value: (row) => row.reason },
  ];
  const FINDING_COLUMNS: Column<Finding>[] = [
    { label: "Decision", value: (row) => row.label },
    { label: "Count", value: (row) => row.count, numeric: true },
  ];
  const TIME_COLUMNS: Column<Measure>[] = [
    { label: "Measure", value: (row) => row.measure },
    { label: "Value", value: (row) => row.value, numeric: true },
  ];
  const CATEGORY_COLUMNS: Column<Category>[] = [
    { label: "Category", value: (row) => row.category },
    { label: "Dismissed", value: (row) => row.dismissed, numeric: true },
    { label: "Decided", value: (row) => row.decided, numeric: true },
  ];

  const measures = $derived<Measure[]>(
    view
      ? [
          { measure: "Median", value: view.time.median },
          { measure: "P90", value: view.time.p90 },
          { measure: "Timed findings", value: view.time.timed },
          { measure: "Not timed", value: view.time.notTimed },
        ]
      : [],
  );

  $effect(() => {
    return key === null ? undefined : resources.show(key);
  });
</script>

{#if remote}
  <OverviewSection name="analytics" title="Review analytics" card class="mt-8">
    <Card>
      <div class="flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <SectionLabel>Review analytics</SectionLabel>
        <span class="mono text-[11px] text-fg-3">{remote}</span>
        {#if view}
          <span class="text-[11.5px] text-fg-3" data-testid="analytics-unreadable">
            {view.unreadable} unreadable bucket{view.unreadable === 1 ? "" : "s"}
          </span>
        {/if}
      </div>

      {#if view}
        <div class="mt-3 grid gap-4 md:grid-cols-2">
          <div class="md:col-span-2">
            <p class={LABEL}>Reviews by flow</p>
            <DataTable
              columns={FLOW_COLUMNS}
              rows={view.flows}
              rowKey={(row) => row.flow}
              empty="No completed reviews yet"
            />
          </div>

          <div class="md:col-span-2">
            <p class={LABEL}>By kind of finding</p>
            <DataTable
              columns={KIND_COLUMNS}
              rows={view.kinds}
              rowKey={(row) => row.category}
              empty="No findings raised yet"
            />
          </div>

          <div>
            <p class={LABEL}>Reviews by depth</p>
            <DataTable
              columns={DEPTH_COLUMNS}
              rows={view.depths}
              rowKey={(row) => row.depth}
              empty="No completed reviews yet"
            />
          </div>

          <div>
            <p class={LABEL}>How findings ended</p>
            <DataTable columns={FINDING_COLUMNS} rows={view.findings} rowKey={(row) => row.label} />
          </div>

          <div>
            <p class={LABEL}>Time to decide</p>
            <DataTable columns={TIME_COLUMNS} rows={measures} rowKey={(row) => row.measure} />
          </div>

          <div>
            <p class={LABEL}>Most often dismissed</p>
            <DataTable
              columns={CATEGORY_COLUMNS}
              rows={view.categories}
              rowKey={(row) => row.category}
              empty="No dismissed findings yet"
            />
          </div>
        </div>
      {:else}
        <p class="mt-2 text-[12.5px] text-fg-3">Loading review analytics…</p>
      {/if}
    </Card>
  </OverviewSection>
{/if}

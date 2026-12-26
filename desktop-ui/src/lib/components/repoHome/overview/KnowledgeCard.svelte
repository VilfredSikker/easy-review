<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import DataTable, { type Column } from "$lib/components/ui/DataTable.svelte";
  import Pill from "$lib/components/ui/Pill.svelte";
  import type { KnowledgeCardView, KnowledgeLine } from "$lib/repoHome/overviewModel";
  import SectionCard from "./SectionCard.svelte";

  interface Props {
    view: KnowledgeCardView | null;
    local: boolean;
    neverSetUp: boolean;
    busy: boolean;
    href: (doc?: string) => string;
    setupHref: string;
    onrefresh: (docId: string) => void;
  }
  const { view, local, neverSetUp, busy, href, setupHref, onrefresh }: Props = $props();

  const columns: Column<KnowledgeLine>[] = [
    { label: "Doc", value: (row) => row.title, cell: titleCell },
    { label: "Routes", value: (row) => row.routes, cell: routesCell },
    { label: "Since it was written", value: (row) => row.detail, cell: freshnessCell },
    { label: " ", value: (row) => row.id, cell: actionCell },
  ];
</script>

{#snippet titleCell(row: KnowledgeLine)}
  <a class="font-medium text-fg no-underline hover:underline" href={href(row.id)}>{row.title}</a>
{/snippet}
{#snippet routesCell(row: KnowledgeLine)}
  <span class="font-mono text-fg-3">{row.routes}</span>
{/snippet}
{#snippet freshnessCell(row: KnowledgeLine)}
  <Pill tone={row.tone}>{row.label}</Pill>
  <span class="ml-1.5 text-fg-3">{row.detail}</span>
{/snippet}
{#snippet actionCell(row: KnowledgeLine)}
  <span class="flex justify-end">
    {#if row.refreshable && local}
      <Button size="sm" disabled={busy} onclick={() => onrefresh(row.id)} aria-label="Refresh {row.title}">Refresh</Button>
    {:else}
      <a class="text-[12px] text-fg-3 no-underline hover:text-fg" href={href(row.id)} aria-label="Open {row.title}">Open</a>
    {/if}
  </span>
{/snippet}

<SectionCard title="Knowledge base" name="knowledge" note="Reviews read the docs whose routes match the changed files" wide>
  {#if !view}
    <p class="m-0 text-[12.5px] text-fg-3">Loading knowledge…</p>
  {:else if view.damaged}
    <p class="m-0 text-[12.5px] text-warning">The knowledge file can't be read.</p>
  {:else if view.total === 0}
    <p class="m-0 text-[12.5px] text-fg-3">
      No knowledge docs yet.
      {#if neverSetUp}<a class="text-accent" href={setupHref}>Run setup to write the first ones.</a>{/if}
    </p>
  {:else}
    <DataTable {columns} rows={view.rows} rowKey={(row) => row.id} />
    {#if view.total > view.rows.length}
      <a class="text-[12px] text-accent no-underline" href={href()}>All {view.total} docs</a>
    {/if}
  {/if}
  {#if view && view.pending > 0}
    <a class="text-[12px] text-warning no-underline" href={href()}>
      {view.pending} proposed {view.pending === 1 ? "change is" : "changes are"} waiting
    </a>
  {/if}
</SectionCard>

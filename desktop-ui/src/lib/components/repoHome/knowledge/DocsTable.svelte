<script lang="ts">
  import DataTable, { type Column } from "$lib/components/ui/DataTable.svelte";
  import type { KnowledgeRow } from "$lib/protocol/generated/KnowledgeRow";
  import {
    FRESHNESS_LABEL,
    FRESHNESS_TONE,
    byText,
    changeText,
    routesText,
    stampText,
  } from "./knowledgeModel";

  interface Props {
    docs: KnowledgeRow[];
    selected: string | null;
    pendingCount: (id: string) => number;
    href: (id: string) => string;
    empty: string;
  }
  const { docs, selected, pendingCount, href, empty }: Props = $props();

  const columns: Column<KnowledgeRow>[] = [
    { label: "Doc", value: (doc) => doc.title, cell: title },
    { label: "Part and routes", value: (doc) => routesText(doc.routes), cell: routes },
    { label: "Since checked", value: (doc) => FRESHNESS_LABEL[doc.freshness], cell: freshness },
    { label: "Checked at", value: stampText },
    { label: "By", value: byText },
  ];
</script>

{#snippet title(doc: KnowledgeRow)}
  <a
    class="font-medium text-fg no-underline hover:underline aria-[current]:text-accent"
    href={href(doc.id)}
    aria-current={selected === doc.id ? "true" : undefined}
    data-testid="knowledge-doc-{doc.id}">{doc.title}</a
  >
  {#if pendingCount(doc.id) > 0}<span class="ml-1.5 text-[11px] text-accent">{pendingCount(doc.id)} to review</span>{/if}
{/snippet}

{#snippet routes(doc: KnowledgeRow)}
  {#if doc.part}<span class="block">{doc.part}</span>{/if}
  <span class="block break-all font-mono text-[11px] text-fg-3">{routesText(doc.routes)}</span>
{/snippet}

{#snippet freshness(doc: KnowledgeRow)}
  <span class="font-medium {FRESHNESS_TONE[doc.freshness]}" data-testid="knowledge-state-{doc.id}"
    >{FRESHNESS_LABEL[doc.freshness]}</span
  >
  {#if changeText(doc)}<span class="text-fg-3"> · {changeText(doc)}</span>{/if}
{/snippet}

<DataTable {columns} rows={docs} rowKey={(doc) => doc.id} {empty} />

<script lang="ts">
  import Pill from "$lib/components/ui/Pill.svelte";
  import type { RepoFindingRow } from "$lib/protocol/generated/RepoFindingRow";
  import type { FindingsCardView } from "$lib/repoHome/overviewModel";
  import SectionCard from "./SectionCard.svelte";

  interface Props {
    view: FindingsCardView | null;
    busy: boolean;
    onopen: (row: RepoFindingRow) => void;
  }
  const { view, busy, onopen }: Props = $props();
</script>

<SectionCard
  title="Needs a decision"
  name="findings"
  note={view && view.total > view.rows.length ? `Top ${view.rows.length} of ${view.total}` : undefined}
>
  {#if !view}
    <p class="m-0 text-[12.5px] text-fg-3">Loading findings…</p>
  {:else}
    <ul class="m-0 flex list-none flex-col gap-1 p-0">
      {#each view.rows as finding (finding.key)}
        <li>
          <button
            type="button"
            class="flex w-full items-baseline gap-2 rounded-md px-1 py-1 text-left hover:bg-hover"
            disabled={busy}
            onclick={() => onopen(finding.row)}
          >
            <Pill tone={finding.tone}>{finding.severity}</Pill>
            <span class="min-w-0 flex-1">
              <span class="block truncate text-[13px] text-fg">{finding.title}</span>
              <span class="block truncate font-mono text-[11px] text-fg-3">{finding.where} · {finding.source}</span>
            </span>
          </button>
        </li>
      {:else}
        <li class="text-[12.5px] text-fg-3">No findings are waiting for a decision.</li>
      {/each}
    </ul>
  {/if}
</SectionCard>

<script lang="ts">
  import type { PrCardView, PrLine } from "$lib/repoHome/overviewModel";
  import SectionCard from "./SectionCard.svelte";

  interface Props {
    view: PrCardView | null;
    busy: boolean;
    onopen: (number: number) => void;
  }
  const { view, busy, onopen }: Props = $props();
</script>

{#snippet list(heading: string, total: number, rows: PrLine[], empty: string)}
  <div class="flex min-w-0 flex-col gap-1">
    <h3 class="m-0 text-[11px] font-medium uppercase tracking-[.06em] text-fg-3">{heading} ({total})</h3>
    <ul class="m-0 flex list-none flex-col p-0">
      {#each rows as pr (pr.number)}
        <li>
          <button
            type="button"
            class="flex w-full items-baseline gap-2 rounded-md px-1 py-1 text-left hover:bg-hover"
            disabled={busy}
            onclick={() => onopen(pr.number)}
          >
            <span class="shrink-0 font-mono text-[12px] text-fg-3">#{pr.number}</span>
            <span class="min-w-0 flex-1 truncate text-[13px] text-fg">{pr.title}</span>
            {#if pr.meta}<span class="shrink-0 text-[11px] text-muted">{pr.meta}</span>{/if}
          </button>
        </li>
      {:else}
        <li class="text-[12.5px] text-fg-3">{empty}</li>
      {/each}
    </ul>
  </div>
{/snippet}

<SectionCard title="Pull requests" name="prs" wide>
  {#if !view}
    <p class="m-0 text-[12.5px] text-fg-3">Loading pull requests…</p>
  {:else}
    <div class="grid gap-4 md:grid-cols-2">
      {@render list("Waiting for you", view.toReviewTotal, view.toReview, "Nobody is waiting for your review.")}
      {@render list("Yours", view.mineTotal, view.mine, "You have no open pull requests here.")}
    </div>
  {/if}
</SectionCard>

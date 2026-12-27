<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import type { MemoryProposalAction } from "$lib/protocol/generated/MemoryProposalAction";
  import type { MemoryCardView } from "$lib/repoHome/overviewModel";
  import SectionCard from "./SectionCard.svelte";

  interface Props {
    view: MemoryCardView | null;
    busy: boolean;
    href: string;
    ondecide: (action: MemoryProposalAction) => Promise<boolean>;
  }
  const { view, busy, href, ondecide }: Props = $props();

  let editing = $state<string | null>(null);
  let draft = $state("");

  function edit(id: string, text: string) {
    editing = id;
    draft = text;
  }

  async function keepEdited(id: string) {
    const text = draft.trim();
    if (text === "") return;
    if ((await ondecide({ kind: "keep_edited", id, text })) && editing === id) editing = null;
  }
</script>

<SectionCard
  title="Memory proposed by agents"
  name="memory"
  link={{ href, label: view ? `All ${view.waitingTotal}` : "All" }}
>
  {#if !view}
    <p class="m-0 text-[12.5px] text-fg-3">Loading memory…</p>
  {:else}
    {#if view.fromVotes}
      <p class="m-0 text-[12px] text-fg-3" data-testid="overview-github-votes">{view.fromVotes}</p>
    {/if}
    {#each view.waiting as entry (entry.id)}
      <article class="flex flex-col gap-2 rounded-lg border border-line bg-card px-3.5 py-3" data-testid="overview-proposal">
        {#if editing === entry.id}
          <textarea
            bind:value={draft}
            rows="3"
            aria-label="Entry text"
            class="w-full rounded-md border border-hairline bg-transparent px-2 py-1 text-[13px] text-fg-2 outline-none focus:border-border"
          ></textarea>
        {:else}
          <p class="m-0 whitespace-pre-wrap text-[13.5px] text-fg">{entry.text}</p>
        {/if}
        <p class="m-0 text-[12px] text-fg-3">{entry.provenance}</p>
        {#if entry.fromContributor}
          <p class="m-0 text-[12px] text-warning">Came from a contributor's PR: check before keeping</p>
        {/if}
        <div class="flex flex-wrap gap-2">
          {#if editing === entry.id}
            <Button variant="primary" disabled={busy || draft.trim() === ""} onclick={() => void keepEdited(entry.id)}>
              Keep edited
            </Button>
            <Button variant="ghost" onclick={() => (editing = null)}>Cancel</Button>
          {:else}
            <Button variant="primary" disabled={busy} onclick={() => void ondecide({ kind: "keep", id: entry.id })}>Keep</Button>
            <Button disabled={busy} onclick={() => edit(entry.id, entry.text)}>Edit</Button>
            <Button variant="ghost" disabled={busy} onclick={() => void ondecide({ kind: "reject", id: entry.id })}>
              Reject
            </Button>
          {/if}
        </div>
      </article>
    {:else}
      <p class="m-0 text-[12.5px] text-fg-3">Nothing is waiting for you.</p>
    {/each}
    <p class="m-0 text-[12px] text-muted">{view.footer}</p>
  {/if}
</SectionCard>

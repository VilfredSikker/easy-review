<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import Pill from "$lib/components/ui/Pill.svelte";
  import type { MemoryProposalAction } from "$lib/protocol/generated/MemoryProposalAction";
  import type { MemoryRow } from "$lib/protocol/generated/MemoryRow";
  import { KIND_LABEL, provenanceLine } from "./memoryPageModel";

  interface Props {
    row: MemoryRow;
    ondecide: (action: MemoryProposalAction) => Promise<boolean>;
    startOpen?: boolean;
  }
  const { row, ondecide, startOpen = false }: Props = $props();

  let editing = $state(false);
  let draft = $state("");
  let opened = $state<boolean | null>(null);
  const evidenceOpen = $derived(opened ?? startOpen);

  function startEditing() {
    draft = row.text;
    editing = true;
  }

  async function keepEdited() {
    const text = draft.trim();
    if (text === "") return;
    if (await ondecide({ kind: "keep_edited", id: row.id, text })) editing = false;
  }
</script>

<article class="flex flex-col gap-2 rounded-lg border border-line bg-card px-4 py-3.5" data-testid="memory-waiting">
  {#if row.kind || row.scope}
    <div class="flex flex-wrap gap-1.5">
      {#if row.kind}<Pill>{KIND_LABEL[row.kind]}</Pill>{/if}
      {#if row.scope}<Pill>{row.scope}</Pill>{/if}
    </div>
  {/if}
  {#if editing}
    <textarea
      bind:value={draft}
      rows="3"
      aria-label="Entry text"
      class="w-full rounded-md border border-border bg-transparent px-2 py-1 text-[13px] text-fg outline-none"
      onkeydown={(e) => {
        if (e.key === "Escape") {
          e.stopPropagation();
          editing = false;
        }
      }}
    ></textarea>
  {:else}
    <p class="m-0 whitespace-pre-wrap text-[14px] leading-normal text-fg">{row.text}</p>
  {/if}
  <p class="m-0 text-[12px] leading-normal text-fg-3">{provenanceLine(row)}</p>
  {#if row.fromContributor}
    <p class="m-0 text-[12px] leading-normal text-warning" data-testid="memory-contributor">
      From a contributor's PR. Read the evidence: text in a PR can steer what an agent proposes.
    </p>
  {/if}
  <div class="flex flex-wrap gap-2">
    {#if editing}
      <Button variant="secondary" disabled={draft.trim() === ""} onclick={() => void keepEdited()}>Keep edited</Button>
      <Button variant="ghost" onclick={() => (editing = false)}>Cancel</Button>
    {:else}
      <Button
        variant={row.fromContributor ? "secondary" : "primary"}
        onclick={() => void ondecide({ kind: "keep", id: row.id })}>Keep</Button
      >
      <Button variant="secondary" onclick={startEditing}>Edit, then keep</Button>
      <Button variant="ghost" onclick={() => void ondecide({ kind: "reject", id: row.id })}>Reject</Button>
      <Button variant="ghost" onclick={() => (opened = !evidenceOpen)}>
        {evidenceOpen ? "Hide evidence" : "Show evidence"}
      </Button>
    {/if}
  </div>
  {#if evidenceOpen}
    <ul class="m-0 grid list-none gap-1 border-t border-hairline p-0 pt-2" aria-label="Evidence">
      {#each row.evidenceDetail ?? [] as item, index (`${item.repeatKey}:${index}`)}
        <li class="text-[12px] text-fg-3">
          {item.pr === null ? "No PR" : `PR #${item.pr}`} · {item.disposition.replaceAll("_", " ")} ·
          <span class="font-mono">{item.repeatKey}</span> · {item.recordedAt.slice(0, 10)}
        </li>
      {:else}
        <li class="text-[12px] text-fg-3">No evidence was recorded for this entry.</li>
      {/each}
    </ul>
  {/if}
</article>

<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import DataTable, { type Column } from "$lib/components/ui/DataTable.svelte";
  import Pill from "$lib/components/ui/Pill.svelte";
  import type { MemoryEdit } from "$lib/protocol/generated/MemoryEdit";
  import type { MemoryRow } from "$lib/protocol/generated/MemoryRow";
  import { KIND_LABEL, lastUsedLabel, scopeLabel, sourceLabel, usedLabel } from "./memoryPageModel";

  interface Props {
    rows: MemoryRow[];
    onedit: (edit: MemoryEdit) => Promise<boolean>;
  }
  const { rows, onedit }: Props = $props();

  let editing = $state<string | null>(null);
  let deleting = $state<string | null>(null);
  let draft = $state("");

  const columns: Column<MemoryRow>[] = [
    { label: "Entry", value: (row) => row.text, cell: entryCell },
    { label: "Scope and kind", value: scopeLabel, cell: scopeCell },
    { label: "Where it came from", value: sourceLabel },
    { label: "Used (30d)", value: usedLabel, numeric: true },
    { label: "Last used", value: (row) => lastUsedLabel(row) },
  ];

  async function toggle(box: HTMLInputElement, row: MemoryRow) {
    if (!(await onedit({ kind: "set_enabled", id: row.id, enabled: !row.enabled }))) box.checked = row.enabled;
  }

  function startEditing(row: MemoryRow) {
    editing = row.id;
    draft = row.text;
  }

  async function save() {
    const id = editing;
    const text = draft.trim();
    if (id === null || text === "") return;
    if ((await onedit({ kind: "edit", id, text })) && editing === id) editing = null;
  }

  async function remove(id: string) {
    if (deleting !== id) {
      deleting = id;
      return;
    }
    if (await onedit({ kind: "delete", id })) deleting = null;
  }
</script>

{#snippet entryCell(row: MemoryRow)}
  <div class="flex items-start gap-2" data-testid="memory-kept">
    <input
      type="checkbox"
      class="mt-0.5"
      checked={row.enabled}
      aria-label={row.enabled ? "Turn this entry off" : "Turn this entry on"}
      onchange={(e) => void toggle(e.currentTarget, row)}
    />
    {#if editing === row.id}
      <div class="min-w-0 flex-1">
        <textarea
          bind:value={draft}
          rows="3"
          aria-label="Entry text"
          class="w-full rounded-md border border-border bg-transparent px-2 py-1 text-[12px] text-fg outline-none"
          onkeydown={(e) => {
            if (e.key === "Escape") {
              e.stopPropagation();
              editing = null;
            }
            if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) void save();
          }}
        ></textarea>
        <div class="mt-1 flex gap-2">
          <Button variant="primary" onclick={() => void save()}>Save</Button>
          <Button variant="ghost" onclick={() => (editing = null)}>Cancel</Button>
        </div>
      </div>
    {:else}
      <div class="min-w-0 flex-1">
        <p class="m-0 whitespace-pre-wrap {row.enabled ? 'text-fg-2' : 'text-fg-3'}">{row.text}</p>
        {#if !row.enabled}<Pill>Off</Pill>{:else if !row.sent}<Pill tone="warning">Over the cap</Pill>{/if}
        {@render actions(row)}
      </div>
    {/if}
  </div>
{/snippet}

{#snippet scopeCell(row: MemoryRow)}
  <span class="mono mr-1 break-words text-[11px] text-fg-3">{scopeLabel(row)}</span>
  {#if row.kind}<Pill>{KIND_LABEL[row.kind]}</Pill>{/if}
{/snippet}

{#snippet actions(row: MemoryRow)}
  <div class="-ml-3 flex flex-wrap gap-1">
    <Button variant="ghost" onclick={() => startEditing(row)}>Edit</Button>
    <Button variant={deleting === row.id ? "danger" : "ghost"} onclick={() => void remove(row.id)}>
      {deleting === row.id ? "Confirm delete" : "Delete"}
    </Button>
  </div>
{/snippet}

<div class="overflow-x-auto">
  <DataTable {columns} {rows} rowKey={(row) => row.id} empty="Nothing kept yet" />
</div>

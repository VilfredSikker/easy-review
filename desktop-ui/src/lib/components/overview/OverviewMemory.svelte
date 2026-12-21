<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import Card from "$lib/components/ui/Card.svelte";
  import CardDeleteButton from "$lib/components/ui/CardDeleteButton.svelte";
  import Pill from "$lib/components/ui/Pill.svelte";
  import SectionLabel from "$lib/components/ui/SectionLabel.svelte";
  import type { MemoryEdit } from "$lib/protocol/generated/MemoryEdit";
  import { app } from "$lib/stores/app.svelte";
  import { memoryKey } from "$lib/stores/memoryWrites";
  import { resources } from "$lib/stores/resourceStore";
  import { tabsResource } from "$lib/stores/tabsResource.svelte";
  import OverviewSection from "./OverviewSection.svelte";
  import { memoryView } from "./overviewMemory";

  const FIELD =
    "w-full rounded-md border border-hairline bg-transparent px-2 py-1 text-[12px] text-fg-2 outline-none placeholder:text-muted focus:border-border";

  const remote = $derived(tabsResource.activeTab?.remote ?? null);
  const key = $derived(remote === null ? null : memoryKey(remote));
  const held = $derived(key === null ? undefined : resources.get(key)?.value);
  const view = $derived(memoryView(held?.kind === "memory" ? held : null));

  let adding = $state("");
  let editing = $state<string | null>(null);
  let draft = $state("");

  $effect(() => {
    return key === null ? undefined : resources.show(key);
  });

  async function send(edit: MemoryEdit): Promise<boolean> {
    if (remote === null) return false;
    try {
      await app.cmd("edit_memory", { remote, edit }, { throwOnError: true });
      return true;
    } catch {
      return false;
    }
  }

  async function add() {
    const text = adding.trim();
    if (text === "") return;
    if (await send({ kind: "add", text })) adding = "";
  }

  async function toggle(box: HTMLInputElement, id: string, enabled: boolean) {
    if (!(await send({ kind: "set_enabled", id, enabled: !enabled }))) box.checked = enabled;
  }

  function startEditing(id: string, text: string) {
    editing = id;
    draft = text;
  }

  async function save() {
    const id = editing;
    const text = draft.trim();
    if (id === null || text === "") return;
    if ((await send({ kind: "edit", id, text })) && editing === id) editing = null;
  }
</script>

{#if remote}
  <OverviewSection name="memory" title="Memory" card class="mt-8">
    <Card>
      <div class="flex flex-wrap items-baseline gap-x-3 gap-y-1">
        <SectionLabel>Memory</SectionLabel>
        <span class="mono text-[11px] text-fg-3">{remote}</span>
        {#if view && view.notSent > 0}
          <span class="text-[11.5px] text-warning" data-testid="memory-not-sent">
            {view.notSent} enabled entr{view.notSent === 1 ? "y is" : "ies are"} over the prompt cap and not sent
          </span>
        {/if}
      </div>
      <p class="m-0 mt-1 text-[11.5px] text-fg-3">
        What reviews of this repository read as its reviewers' preferences. REVIEW.md wins where they disagree.
      </p>

      {#if view}
        <ul class="m-0 mt-3 grid list-none gap-1 p-0" aria-label="Memory entries">
          {#each view.entries as entry (entry.id)}
            <li class="flex items-start gap-2 border-t border-hairline py-1.5" data-testid="memory-entry">
              <input
                type="checkbox"
                checked={entry.enabled}
                aria-label={entry.enabled ? "Turn this entry off" : "Turn this entry on"}
                onchange={(e) => void toggle(e.currentTarget, entry.id, entry.enabled)}
                class="mt-0.5"
              />
              <div class="min-w-0 flex-1">
                {#if editing === entry.id}
                  <textarea
                    bind:value={draft}
                    rows="3"
                    aria-label="Entry text"
                    class={FIELD}
                    onkeydown={(e) => {
                      if (e.key === "Escape") editing = null;
                      if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) void save();
                    }}
                  ></textarea>
                  <div class="mt-1 flex gap-2">
                    <Button size="sm" variant="primary" onclick={() => void save()}>Save</Button>
                    <Button size="sm" variant="ghost" onclick={() => (editing = null)}>Cancel</Button>
                  </div>
                {:else}
                  <p class="m-0 whitespace-pre-wrap text-[12px] {entry.enabled ? 'text-fg-2' : 'text-fg-3'}">{entry.text}</p>
                {/if}
              </div>
              <span title={entry.sourceTitle}><Pill>{entry.source}</Pill></span>
              {#if entry.state}
                <Pill tone={entry.state.tone}>{entry.state.label}</Pill>
              {/if}
              {#if editing !== entry.id}
                <Button size="sm" variant="ghost" onclick={() => startEditing(entry.id, entry.text)}>Edit</Button>
              {/if}
              <CardDeleteButton label="Delete entry" onDelete={() => void send({ kind: "delete", id: entry.id })} />
            </li>
          {:else}
            <li class="border-t border-hairline py-1.5 text-[12px] text-fg-3">Nothing remembered yet</li>
          {/each}
        </ul>
        <form
          class="mt-2 flex gap-2"
          onsubmit={(e) => {
            e.preventDefault();
            void add();
          }}
        >
          <input bind:value={adding} placeholder="Remember something for this repository" aria-label="New memory entry" class={FIELD} />
          <Button type="submit" size="sm" disabled={adding.trim() === ""}>Add</Button>
        </form>
      {:else}
        <p class="m-0 mt-3 text-[12px] text-fg-3">Reading memory…</p>
      {/if}
    </Card>
  </OverviewSection>
{/if}

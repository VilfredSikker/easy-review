<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import FilterChips from "$lib/components/ui/FilterChips.svelte";
  import type { Knowledge } from "$lib/protocol/generated/Knowledge";
  import type { KnowledgeEdit } from "$lib/protocol/generated/KnowledgeEdit";
  import DocDetail from "./DocDetail.svelte";
  import DocForm, { type DocDraft } from "./DocForm.svelte";
  import DocsTable from "./DocsTable.svelte";
  import PendingItem from "./PendingItem.svelte";
  import {
    filterChips,
    pendingFor,
    proposedDocs,
    selectedDoc,
    shownDocs,
    type DocFilter,
  } from "./knowledgeModel";

  interface Props {
    knowledge: Knowledge | null;
    canStamp: boolean;
    filter: DocFilter;
    docId: string | undefined;
    docHref: (id: string) => string;
    onfilter: (filter: DocFilter) => void;
    onedit: (edit: KnowledgeEdit) => Promise<string | null>;
    onrefresh: (docIds: string[]) => Promise<string | null>;
  }
  const { knowledge, canStamp, filter, docId, docHref, onfilter, onedit, onrefresh }: Props = $props();

  let form = $state<{ kind: "new" } | { kind: "edit"; id: string } | null>(null);
  let busy = $state(false);

  const docs = $derived(knowledge ? shownDocs(knowledge.docs, filter) : []);
  const selected = $derived(selectedDoc(docs, docId));
  const proposals = $derived(knowledge ? proposedDocs(knowledge) : []);
  const editing = $derived(form?.kind === "edit" && form.id === selected?.id ? selected : null);
  const selectedId = $derived(selected?.id);
  let failure = $derived.by<string | null>(() => {
    void selectedId;
    void form;
    return null;
  });

  async function run(command: () => Promise<string | null>): Promise<boolean> {
    busy = true;
    failure = await command();
    busy = false;
    return failure === null;
  }

  const edit = (change: KnowledgeEdit) => void run(() => onedit(change));

  async function save(draft: DocDraft, id: string | null) {
    const change: KnowledgeEdit = id === null ? { kind: "add", ...draft } : { kind: "edit", id, ...draft };
    if (await run(() => onedit(change))) form = null;
  }

  const panel = "min-w-0 rounded-[10px] border border-line bg-surface px-5 py-4";
</script>

<div class="min-h-0 flex-1 overflow-auto p-6" role="tabpanel" aria-label="Knowledge" data-testid="repo-home-panel-knowledge">
  {#if !knowledge}
    <p class="m-0 text-[13px] text-muted">Loading knowledge…</p>
  {:else if knowledge.damaged}
    <p class="m-0 text-[13px] text-error" role="alert">The knowledge file can't be read, so nothing here can be changed.</p>
  {:else}
    <div class="flex flex-col gap-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <FilterChips options={filterChips(knowledge.docs)} value={filter} ariaLabel="Filter docs" onchange={onfilter} />
        <Button disabled={busy} onclick={() => (form = { kind: "new" })}>New doc</Button>
      </div>
      {#if failure}<p class="m-0 text-[13px] text-error" role="alert">{failure}</p>{/if}

      {#if proposals.length > 0}
        <section class="flex flex-col gap-2 {panel}" aria-label="Proposed docs">
          <h2 class="m-0 text-[15px] font-semibold text-fg">Proposed docs</h2>
          {#each proposals as item (item.id)}
            <PendingItem {item} current="" {busy} {canStamp} onedit={edit} />
          {/each}
        </section>
      {/if}

      <div class="flex flex-wrap items-start gap-5">
        <section class="flex-[1_1_560px] {panel}" aria-label="Docs">
          <DocsTable
            {docs}
            selected={selected?.id ?? null}
            pendingCount={(id) => pendingFor(knowledge, id).length}
            href={docHref}
            empty={knowledge.docs.length === 0 ? "No knowledge docs yet." : "No doc matches this filter."}
          />
          <p class="mb-0 mt-3 text-[12px] text-muted">
            A doc is out of date when at least {knowledge.staleThresholdPct}% of the lines in its routes changed since it was last
            checked. Change the threshold in Setup.
          </p>
        </section>
        {#if form?.kind === "new"}
          <section class="flex-[1_1_420px] {panel}">
            <DocForm heading="New doc" {busy} onsave={(draft) => void save(draft, null)} oncancel={() => (form = null)} />
          </section>
        {:else if editing}
          <section class="flex-[1_1_420px] {panel}">
            {#key editing.id}
              <DocForm heading="Edit doc" initial={editing} {busy} onsave={(draft) => void save(draft, editing.id)} oncancel={() => (form = null)} />
            {/key}
          </section>
        {:else if selected}
          <section class="flex-[1_1_420px] {panel}">
            {#key selected.id}
              <DocDetail
                doc={selected}
                pending={pendingFor(knowledge, selected.id)}
                {busy}
                {canStamp}
                onrefresh={() => void run(() => onrefresh([selected.id]))}
                onstartedit={() => (form = { kind: "edit", id: selected.id })}
                onedit={edit}
              />
            {/key}
          </section>
        {/if}
      </div>
    </div>
  {/if}
</div>

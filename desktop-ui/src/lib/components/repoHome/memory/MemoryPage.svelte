<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import FilterChips from "$lib/components/ui/FilterChips.svelte";
  import type { Memory } from "$lib/protocol/generated/Memory";
  import type { MemoryEdit } from "$lib/protocol/generated/MemoryEdit";
  import type { MemoryProposalAction } from "$lib/protocol/generated/MemoryProposalAction";
  import MemoryKeptTable from "./MemoryKeptTable.svelte";
  import MemoryRejectedTable from "./MemoryRejectedTable.svelte";
  import MemoryWaitingCard from "./MemoryWaitingCard.svelte";
  import { isFromOwnReview, memoryPageView, type MemoryShow } from "./memoryPageModel";

  interface Props {
    memory: Memory | null;
    show: MemoryShow;
    onshow: (show: MemoryShow) => void;
    onedit: (edit: MemoryEdit) => Promise<boolean>;
    ondecide: (action: MemoryProposalAction) => Promise<boolean>;
  }
  const { memory, show, onshow, onedit, ondecide }: Props = $props();

  const SECTION = "flex min-w-0 flex-col gap-3 rounded-[10px] border border-line bg-surface px-5 py-4";
  const HEADING = "m-0 text-[15px] font-semibold text-fg";

  const view = $derived(memory ? memoryPageView(memory) : null);

  let adding = $state<string | null>(null);

  let keptNone = $state(false);

  async function keepAllOwn() {
    keptNone = false;
    const own = () => view?.waiting.filter(isFromOwnReview).length ?? 0;
    const before = own();
    if (await ondecide({ kind: "keep_all_own" })) keptNone = own() === before;
  }

  async function add() {
    const text = adding?.trim() ?? "";
    if (text === "") return;
    if (await onedit({ kind: "add", text })) adding = null;
  }
</script>

<div class="flex min-h-0 flex-1 flex-col gap-5 overflow-auto p-6" role="tabpanel" aria-label="Memory" data-testid="repo-home-panel-memory">
  {#if !view}
    <p class="m-0 text-[13px] text-muted">Reading memory…</p>
  {:else}
    <div class="flex flex-wrap items-center justify-between gap-3">
      <FilterChips
        ariaLabel="Memory entries by state"
        value={show}
        onchange={onshow}
        options={[
          { value: "waiting", label: "Waiting", count: view.waiting.length },
          { value: "kept", label: "Kept", count: view.kept.length },
          { value: "rejected", label: "Rejected", count: view.rejected.length },
        ]}
      />
      <span class="text-[12px] text-fg-3">Reviews, triage and lenses read kept entries whose scope matches the files they review</span>
    </div>
    {#if view.notSent > 0}
      <p class="m-0 text-[12px] text-warning" data-testid="memory-not-sent">
        {view.notSent} enabled entr{view.notSent === 1 ? "y is" : "ies are"} over the prompt cap and not sent
      </p>
    {/if}
    <div class="flex flex-wrap items-start gap-5">
      {#if show === "waiting"}
        <section class="{SECTION} flex-[1_1_440px]" aria-label="Waiting for you">
          <div class="flex flex-wrap items-baseline justify-between gap-2">
            <h2 class={HEADING}>Waiting for you</h2>
            {#if view.keepAllOwn}
              <Button variant="secondary" onclick={() => void keepAllOwn()}>
                Keep all from your own reviews
              </Button>
            {/if}
          </div>
          {#if keptNone && view.keepAllOwn}
            <p class="m-0 text-[12px] text-warning" role="status">
              Nothing was kept: er does not yet know any of these pull requests as yours. Keep entries one at a time.
            </p>
          {/if}
          {#each view.waiting as row (row.id)}
            <MemoryWaitingCard {row} {ondecide} />
          {:else}
            <p class="m-0 text-[13px] text-fg-3">Nothing is waiting.</p>
          {/each}
          <p class="m-0 text-[12px] text-muted">Nothing a review proposes is used until you keep it.</p>
        </section>
      {/if}
      {#if show === "rejected"}
        <section class="{SECTION} flex-[1_1_100%]" aria-label="Rejected">
          <h2 class={HEADING}>Rejected</h2>
          <MemoryRejectedTable rows={view.rejected} />
        </section>
      {:else}
        <section class="{SECTION} flex-[1_1_520px]" aria-label="Kept">
          <div class="flex flex-wrap items-baseline justify-between gap-2">
            <h2 class={HEADING}>Kept</h2>
            <Button variant="secondary" onclick={() => (adding = adding ?? "")}>New entry</Button>
          </div>
          {#if adding !== null}
            <form
              class="flex gap-2"
              onsubmit={(e) => {
                e.preventDefault();
                void add();
              }}
            >
              <input
                bind:value={adding}
                aria-label="New memory entry"
                placeholder="Remember something for this repository"
                class="w-full rounded-md border border-border bg-transparent px-2 py-1 text-[12px] text-fg outline-none"
              />
              <Button type="submit" disabled={adding.trim() === ""}>Add</Button>
              <Button variant="ghost" onclick={() => (adding = null)}>Cancel</Button>
            </form>
          {/if}
          <MemoryKeptTable rows={view.kept} {onedit} />
          <p class="m-0 text-[12px] leading-normal text-muted">A disabled entry stays but is not sent to reviews.</p>
          <div class="flex flex-col gap-1.5 border-t border-hairline pt-3">
            <h3 class="m-0 text-[14px] font-semibold text-fg">Dismiss and remember why</h3>
            <p class="m-0 text-[13px] leading-normal text-fg-3">
              When you dismiss a finding in a review, add a reason and it becomes a kept entry straight away, scoped to the
              finding's folder.
            </p>
          </div>
        </section>
      {/if}
    </div>
  {/if}
</div>

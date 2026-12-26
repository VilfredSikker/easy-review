<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import Card from "$lib/components/ui/Card.svelte";
  import FilterChips from "$lib/components/ui/FilterChips.svelte";
  import {
    AREA_FILTERS,
    TRIGGER_FILTERS,
    areaCounts,
    filterRows,
    groupByDay,
    latestRun,
    setupRunView,
    triggerCounts,
    type AreaFilter,
    type TriggerFilter,
  } from "./activityModel";
  import type { ActivityData } from "./activityReader";
  import ActivityTable from "./ActivityTable.svelte";
  import { dayClock } from "./dayClock";
  import ResetJournalModal from "./ResetJournalModal.svelte";
  import SetupRunDetail from "./SetupRunDetail.svelte";
  import UndoRunModal from "./UndoRunModal.svelte";

  interface Props {
    data: ActivityData;
    hasRemote: boolean;
    trigger: TriggerFilter;
    area: AreaFilter;
    run: string | null;
    now?: () => Date;
    onfilter: (trigger: TriggerFilter, area: AreaFilter) => void;
    onselect: (runId: string) => void;
  }

  const { data, hasRemote, trigger, area, run, now = () => new Date(), onfilter, onselect }: Props = $props();

  const activity = $derived(data.activity);
  const rows = $derived(activity?.entries ?? []);
  const clock = dayClock(() => now());
  const today = $derived.by(() => {
    void activity;
    return clock();
  });
  const days = $derived(groupByDay(filterRows(rows, trigger, area), today));
  const selected = $derived(run !== null && setupRunView(rows, run) ? run : latestRun(rows));
  const detail = $derived(selected === null ? null : setupRunView(rows, selected));
  const oldest = $derived(rows.at(-1)?.id);

  const triggerOptions = $derived.by(() => {
    const counts = activity ? triggerCounts(activity) : null;
    return TRIGGER_FILTERS.map((option) => ({ ...option, count: counts?.[option.value] }));
  });
  const areaOptions = $derived.by(() => {
    const counts = activity ? areaCounts(activity) : null;
    return AREA_FILTERS.map((option) => ({ ...option, count: counts?.[option.value] }));
  });

  let dialog = $state<"undo" | "reset" | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);

  function messageOf(thrown: unknown): string {
    if (thrown instanceof Error) return thrown.message;
    const message = (thrown as { message?: unknown } | null)?.message;
    return typeof message === "string" ? message : String(thrown);
  }

  const emptyText = $derived.by(() => {
    if (rows.length === 0) return "Nothing has changed yet.";
    return activity?.hasOlder
      ? "Nothing here matches in the entries shown. Show older to look further back."
      : "Nothing matches these filters.";
  });

  function open(which: "undo" | "reset") {
    error = null;
    dialog = which;
  }

  function close() {
    if (busy) return;
    dialog = null;
    error = null;
  }

  async function perform(action: () => Promise<void>) {
    busy = true;
    error = null;
    try {
      await action();
      dialog = null;
    } catch (thrown) {
      error = messageOf(thrown);
    } finally {
      busy = false;
    }
  }
</script>

<div class="min-h-0 flex-1 overflow-auto p-6" role="tabpanel" aria-label="Activity" data-testid="repo-home-panel-activity">
  {#if !hasRemote}
    <p class="m-0 text-[13px] text-muted">Activity needs a project with a GitHub repository.</p>
  {:else if activity === null}
    <p class="m-0 text-[13px] text-muted">Loading the journal…</p>
  {:else if activity.damaged}
    <div class="flex flex-wrap items-center justify-between gap-3 rounded-lg border border-error/40 bg-error/10 px-4 py-3 text-[13px]" role="alert" data-testid="journal-damaged">
      <span class="text-fg">The journal can't be read. New changes are still made, but they are not recorded.</span>
      <Button onclick={() => open("reset")}>Start a new journal</Button>
    </div>
  {:else}
    <div class="flex flex-col gap-4">
      <div class="flex flex-wrap items-center justify-between gap-3">
        <div data-testid="trigger-filters">
          <FilterChips options={triggerOptions} value={trigger} ariaLabel="Triggered by" onchange={(value) => onfilter(value, area)} />
        </div>
        <div data-testid="area-filters">
          <FilterChips options={areaOptions} value={area} ariaLabel="Area" onchange={(value) => onfilter(trigger, value)} />
        </div>
      </div>
      <div class="flex flex-wrap items-start gap-4">
        <Card class="flex min-w-0 flex-[1_1_600px] flex-col gap-3">
          <div class="flex flex-wrap items-baseline justify-between gap-2">
            <h2 class="m-0 text-[15px] font-semibold text-fg">Changes to this repo's knowledge</h2>
            <span class="text-[12px] text-fg-3">Every write to knowledge, memory, the map and setup</span>
          </div>
          {#each days as day (day.key)}
            <section class="flex flex-col gap-1">
              <h3 class="m-0 text-[13px] font-semibold text-fg-3">{day.label}</h3>
              <ActivityTable rows={day.rows} {selected} {onselect} />
            </section>
          {:else}
            <p class="m-0 text-[13px] text-muted">{emptyText}</p>
          {/each}
          {#if activity.hasOlder && oldest}
            <div><Button disabled={busy} onclick={() => perform(() => data.showOlder(oldest))}>Show older</Button></div>
          {/if}
          {#if error && dialog === null}<p class="m-0 text-[12px] text-error" role="alert">{error}</p>{/if}
        </Card>
        {#if detail}
          <div class="min-w-0 flex-[1_1_300px]">
            <SetupRunDetail view={detail} now={today} onundo={() => open("undo")} />
          </div>
        {/if}
      </div>
    </div>
  {/if}
  <UndoRunModal
    view={dialog === "undo" ? detail : null}
    {busy}
    {error}
    onconfirm={() => detail && perform(() => data.undoRun(detail.runId))}
    onclose={close}
  />
  <ResetJournalModal
    open={dialog === "reset"}
    {busy}
    {error}
    onconfirm={() => perform(() => data.startNewJournal())}
    onclose={close}
  />
</div>

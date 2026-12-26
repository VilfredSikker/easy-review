<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import Card from "$lib/components/ui/Card.svelte";
  import { changeText, groupByDay, timeOfDay, triggerText, type SetupRunView } from "./activityModel";

  interface Props {
    view: SetupRunView;
    now: Date;
    onundo: () => void;
  }

  const { view, now, onundo }: Props = $props();

  const when = $derived(`${groupByDay([view.written], now)[0]?.label ?? ""} ${timeOfDay(view.written.at)}`);
  const STATES = {
    written: "written",
    restored: "put back",
    restored_unchanged: "unchanged items put back",
    not_restored: "not put back",
    kept: "kept as it is",
  } as const;
</script>

<Card class="flex min-w-0 flex-col gap-3">
  <div class="flex items-baseline justify-between gap-2" data-testid="setup-run-detail">
    <h2 class="m-0 text-[15px] font-semibold text-fg">Setup ran</h2>
    {#if view.undone}<span class="text-[12px] text-warning">Undone</span>{/if}
  </div>
  <p class="m-0 text-[13px] text-fg-3">{when} · {triggerText(view.written.trigger)}</p>
  <ul class="m-0 flex list-none flex-col gap-2 p-0 text-[13px]">
    {#each view.areas as area (area.subject)}
      <li class="flex justify-between gap-3">
        <span class="text-fg-2">{area.label}</span>
        <span class="text-fg-3">{STATES[area.state]}</span>
      </li>
    {/each}
  </ul>
  {#if view.alsoFromRun.length > 0}
    <div class="flex flex-col gap-1.5 border-t border-hairline pt-3 text-[13px]">
      <span class="text-fg-3">Also from this run</span>
      {#each view.alsoFromRun as row (row.id)}
        {@const text = changeText(row)}
        <span class="text-fg-2">{text.title}{text.detail ? `: ${text.detail}` : ""}</span>
      {/each}
    </div>
  {/if}
  {#if view.canUndo}
    <div><Button onclick={onundo}>Undo this run</Button></div>
  {:else if !view.undone}
    <p class="m-0 text-[12px] text-fg-3">This run can't be undone.</p>
  {/if}
</Card>

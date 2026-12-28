<script lang="ts">
  import Pill from "$lib/components/ui/Pill.svelte";
  import type { ArchMap } from "$lib/protocol/generated/ArchMap";
  import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
  import type { CallModel } from "./archLayout";
  import { CLEAR, select, type Patch } from "./archState";
  import { BUTTON } from "./archStyle";
  import { nameOf, referencesText } from "./archText";

  interface Props {
    call: CallModel;
    map: ArchMap;
    overlay: ArchOverlay | null;
    onchange: (patch: Patch) => void;
  }
  const { call, map, overlay, onchange }: Props = $props();

  const from = $derived(nameOf(call.from, map));
  const to = $derived(nameOf(call.to, map));
  const port = $derived(call.port ? nameOf(call.port, map) : null);
</script>

<div class="flex flex-col gap-3.5" data-testid="arch-call-panel" data-call={`${call.from}>${call.to}`}>
  <div class="flex items-start gap-2">
    <div class="flex min-w-0 flex-col gap-1.5">
      <span class="flex gap-1">
        <Pill>Call</Pill>
        {#if call.added && overlay}<Pill tone="success">new in #{overlay.pr}</Pill>{/if}
      </span>
      <h2 class="m-0 text-[16px] font-semibold text-fg">{from} → {to}</h2>
      <span class="text-[12px] text-fg-3">{referencesText(call.references)}</span>
    </div>
    <button type="button" class="ml-auto p-0.5 text-[15px] leading-none text-muted hover:text-fg" aria-label="Close" onclick={() => onchange(CLEAR)}>✕</button>
  </div>

  {#if call.bypass}
    <div class="flex flex-col gap-0.5 border-l-2 border-error py-0.5 pl-2.5 text-[12.5px]" data-testid="arch-call-rule">
      <span class="font-semibold text-fg">Breaks a rule: skips a declared port</span>
      <span class="text-fg-2">
        {#if port}{to}'s declared port is {port}. This call goes around it.{:else}This call goes around {to}'s declared port.{/if}
      </span>
    </div>
  {/if}

  <div class="flex flex-wrap gap-1.5">
    <button type="button" class={BUTTON} onclick={() => onchange(select(call.from))}>Go to {from}</button>
    <button type="button" class={BUTTON} onclick={() => onchange(select(call.to))}>Go to {to}</button>
  </div>

  {#if call.bypass}
    <p class="m-0 text-[12.5px] text-fg-3">If this is on purpose, record it as an exception in architecture.json and the map stops flagging it.</p>
  {/if}
</div>

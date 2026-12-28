<script lang="ts">
  import type { ArchMap } from "$lib/protocol/generated/ArchMap";
  import { changesNothing, type MapChange } from "./archChange";
  import type { ArchState, Patch } from "./archState";
  import { changeSentence, itemOn, nothingText, stripItems, type Tone } from "./archStrip";

  interface Props {
    map: ArchMap;
    change: MapChange;
    state: Pick<ArchState, "part" | "edge">;
    onchange: (patch: Patch) => void;
  }
  const { map, change, state: at, onchange }: Props = $props();

  const quiet = $derived(change.lens === "pr" && changesNothing(change));
  const said = $derived(changeSentence(change));
  const items = $derived(stripItems(change, map));
  const TONE: Readonly<Record<Tone, string>> = {
    bad: "text-error",
    add: "text-success",
    rm: "text-muted",
    chg: "text-emphasis",
    mv: "text-warning",
    warn: "text-warning",
  };
</script>

<div class="flex flex-col gap-1.5 border-b border-line bg-surface px-3.5 py-2" data-testid="arch-strip" data-lens={change.lens}>
  {#if quiet}
    <p class="m-0 pt-0.5 text-[13px] text-fg" data-testid="arch-strip-say">{nothingText(change)}</p>
  {:else}
    <p class="m-0 truncate pt-0.5 text-[13px] text-fg" data-testid="arch-strip-say">
      {#each said as part, index (index)}<span class="{part.bold ? 'font-semibold' : ''} {part.tone ? TONE[part.tone] : ''}">{part.text}</span>{/each}
    </p>
    {#if items.length > 0}
      <div class="flex min-w-0 gap-[5px] overflow-x-auto pb-0.5" style="scrollbar-width:thin">
        {#each items as item (item.key)}
          {@const on = itemOn(item, at)}
          <button
            type="button"
            class="inline-flex shrink-0 items-center gap-1.5 rounded-md border bg-bg px-2 py-0.5 text-[12px] whitespace-nowrap {on
              ? 'border-fg text-fg'
              : 'border-border text-fg-2 hover:border-fg-3'}"
            aria-pressed={on}
            onclick={() => onchange(item.target)}
            data-testid="arch-strip-item"
            data-tone={item.tone}
          >
            <span class="font-mono text-[11px] font-semibold {TONE[item.tone]}">{item.mark}</span>{item.text}
          </button>
        {/each}
      </div>
    {/if}
  {/if}
</div>

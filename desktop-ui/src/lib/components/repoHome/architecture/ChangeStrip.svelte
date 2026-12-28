<script lang="ts">
  import { untrack } from "svelte";
  import type { Attachment } from "svelte/attachments";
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
  const FADE = "28px";

  let edges = $state({ before: false, after: false });
  const mask = $derived.by(() => {
    if (!edges.before && !edges.after) return null;
    const left = edges.before ? `transparent, black ${FADE}` : "black";
    const right = edges.after ? `black calc(100% - ${FADE}), transparent` : "black";
    return `linear-gradient(to right, ${left}, ${right})`;
  });

  const overflow: Attachment<HTMLDivElement> = (el) => {
    const measure = () => {
      const before = el.scrollLeft > 1;
      const after = el.scrollLeft + el.clientWidth < el.scrollWidth - 1;
      if (before !== edges.before || after !== edges.after) edges = { before, after };
    };
    const wheel = (event: WheelEvent) => {
      if (el.scrollWidth <= el.clientWidth || Math.abs(event.deltaX) >= Math.abs(event.deltaY)) return;
      event.preventDefault();
      el.scrollLeft += event.deltaY;
    };
    const resized = typeof ResizeObserver === "undefined" ? null : new ResizeObserver(measure);
    resized?.observe(el);
    if (el.firstElementChild) resized?.observe(el.firstElementChild);
    el.addEventListener("scroll", measure, { passive: true });
    el.addEventListener("wheel", wheel, { passive: false });
    untrack(measure);
    return () => {
      resized?.disconnect();
      el.removeEventListener("scroll", measure);
      el.removeEventListener("wheel", wheel);
    };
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
      <div
        class="min-w-0 overflow-x-auto pb-0.5"
        style="scrollbar-width:thin"
        style:mask-image={mask}
        style:-webkit-mask-image={mask}
        {@attach overflow}
        data-testid="arch-strip-items"
        data-before={edges.before}
        data-after={edges.after}
      >
        <div class="flex w-max gap-[5px]">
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
      </div>
    {/if}
  {/if}
</div>

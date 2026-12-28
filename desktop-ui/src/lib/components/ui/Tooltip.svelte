<script lang="ts">
  import { onDestroy, tick, type Snippet } from "svelte";
  import { TOOLTIP_DELAY_MS, tooltipPosition } from "$lib/tooltipPosition";

  interface Props {
    text: string;
    children: Snippet<[string]>;
  }

  const { text, children }: Props = $props();
  const id = $props.id();

  let open = $state(false);
  let placed = $state(false);
  let left = $state(0);
  let top = $state(0);
  let hostEl: HTMLSpanElement | null = $state(null);
  let tipEl: HTMLSpanElement | null = $state(null);
  let timer: ReturnType<typeof setTimeout> | null = null;

  function cancel() {
    if (timer !== null) clearTimeout(timer);
    timer = null;
  }

  function hide() {
    cancel();
    open = false;
    placed = false;
  }

  function schedule() {
    cancel();
    timer = setTimeout(() => void show(), TOOLTIP_DELAY_MS);
  }

  async function show() {
    timer = null;
    open = true;
    await tick();
    if (!open || !hostEl || !tipEl) return;
    const pos = tooltipPosition(
      hostEl.getBoundingClientRect(),
      { width: tipEl.offsetWidth, height: tipEl.offsetHeight },
      { width: window.innerWidth, height: window.innerHeight },
    );
    left = pos.left;
    top = pos.top;
    placed = true;
  }

  function onFocusIn(e: FocusEvent) {
    if (e.target instanceof Element && e.target.matches(":focus-visible")) schedule();
  }

  $effect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") hide();
    };
    window.addEventListener("keydown", onKey, true);
    window.addEventListener("scroll", hide, true);
    window.addEventListener("resize", hide);
    return () => {
      window.removeEventListener("keydown", onKey, true);
      window.removeEventListener("scroll", hide, true);
      window.removeEventListener("resize", hide);
    };
  });

  onDestroy(cancel);
</script>

<span
  bind:this={hostEl}
  class="tip-host"
  role="presentation"
  onpointerenter={schedule}
  onpointerleave={hide}
  onpointerdown={hide}
  onfocusin={onFocusIn}
  onfocusout={hide}
>
  {@render children(id)}
  <span
    bind:this={tipEl}
    {id}
    role="tooltip"
    class="tip"
    class:open
    class:placed
    style:left="{left}px"
    style:top="{top}px"
  >{text}</span>
</span>

<style>
  .tip-host {
    display: inline-flex;
  }
  .tip-host :global(:disabled) {
    pointer-events: none;
  }
  .tip {
    display: none;
    position: fixed;
    z-index: 50;
    width: max-content;
    max-width: min(360px, calc(100vw - 16px));
    padding: 4px 8px;
    border: 1px solid var(--color-border);
    border-radius: 6px;
    background: var(--color-card);
    color: var(--color-fg-2);
    font-size: 11.5px;
    font-weight: 400;
    line-height: 1.35;
    overflow-wrap: anywhere;
    white-space: normal;
    box-shadow: 0 6px 18px color-mix(in srgb, var(--color-ground) 45%, transparent);
    pointer-events: none;
    visibility: hidden;
  }
  .tip.open {
    display: block;
  }
  .tip.open.placed {
    visibility: visible;
  }
</style>

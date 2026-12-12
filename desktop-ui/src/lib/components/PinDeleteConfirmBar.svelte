<script lang="ts">
  import type { PinDeleteTarget } from "$lib/pinDelete";

  interface Props {
    target: PinDeleteTarget;
    ready: boolean;
    onConfirm: () => void;
    onCancel: () => void;
    onPointer: (x: number, y: number) => void;
  }

  const { target, ready, onConfirm, onCancel, onPointer }: Props = $props();

  function onPointerEvent(e: PointerEvent) {
    onPointer(e.clientX, e.clientY);
  }
</script>

<div
  class="flex items-center gap-2 px-2 py-1 border-b border-hairline bg-bg text-xs shrink-0"
  role="group"
  aria-label="Confirm annotation delete"
  data-testid="browser-pin-delete-confirm"
  onpointerenter={onPointerEvent}
  onpointermove={onPointerEvent}
>
  <span class="rounded-full bg-accent text-on-accent text-[10px] w-5 h-5 inline-flex items-center justify-center font-bold shrink-0">{target.index}</span>
  <span class="shrink-0 text-fg">Delete this annotation?</span>
  <span class="min-w-0 flex-1 truncate text-muted" title={target.text}>{target.text}</span>
  <button
    type="button"
    class="shrink-0 rounded px-2 py-0.5 text-muted hover:bg-hover hover:text-fg"
    onclick={onCancel}
    title="Esc"
    data-testid="browser-pin-delete-no"
  >Keep</button>
  <button
    type="button"
    class="shrink-0 rounded px-2 py-0.5 bg-error/15 text-error hover:bg-error/25 focus-visible:ring-1 focus-visible:ring-error aria-disabled:opacity-40 aria-disabled:hover:bg-error/15"
    aria-disabled={!ready}
    onclick={onConfirm}
    data-testid="browser-pin-delete-yes"
  >Delete</button>
</div>

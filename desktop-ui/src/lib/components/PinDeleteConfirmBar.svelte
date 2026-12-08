<script lang="ts">
  import type { PinDeleteTarget } from "$lib/pinDelete";

  interface Props {
    target: PinDeleteTarget;
    onConfirm: () => void;
    onCancel: () => void;
    deleteButton?: HTMLButtonElement | null;
  }

  let { target, onConfirm, onCancel, deleteButton = $bindable(null) }: Props = $props();
</script>

<div
  class="absolute inset-0 z-10 flex items-center gap-2 px-2 bg-bg text-xs"
  role="group"
  aria-label="Confirm annotation delete"
  data-testid="browser-pin-delete-confirm"
>
  <span class="rounded-full bg-accent text-on-accent text-[10px] w-5 h-5 inline-flex items-center justify-center font-bold shrink-0">{target.index}</span>
  <span class="shrink-0 text-fg">Delete this annotation?</span>
  <span class="min-w-0 flex-1 truncate text-muted" title={target.text}>{target.text}</span>
  <button
    bind:this={deleteButton}
    type="button"
    class="shrink-0 rounded px-2 py-0.5 bg-error/15 text-error hover:bg-error/25 focus-visible:ring-1 focus-visible:ring-error"
    onclick={onConfirm}
    data-testid="browser-pin-delete-yes"
  >Delete</button>
  <button
    type="button"
    class="shrink-0 rounded px-2 py-0.5 text-muted hover:bg-hover hover:text-fg"
    onclick={onCancel}
    title="Esc"
    data-testid="browser-pin-delete-no"
  >Keep</button>
</div>

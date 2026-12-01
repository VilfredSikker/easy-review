<script lang="ts">
  import type { Snippet } from "svelte";

  interface Props {
    pos: { top: number; left: number };
    onClose: () => void;
    children: Snippet;
  }

  const { pos, onClose, children }: Props = $props();
</script>

<!-- svelte-ignore a11y_click_events_have_key_events -->
<!-- svelte-ignore a11y_no_static_element_interactions -->
<div class="fixed inset-0 z-40" onclick={onClose}></div>
<div
  class="fixed z-50 bg-ink-800 border border-ink-500 rounded shadow-xl w-64 py-1"
  style="top: {pos.top}px; left: {pos.left}px;"
  role="menu"
>
  {@render children()}
</div>

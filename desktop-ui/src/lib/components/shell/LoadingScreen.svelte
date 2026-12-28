<script lang="ts">
  import AppMark from "$lib/components/AppMark.svelte";
  import { startWindowDrag } from "$lib/windowDrag";
</script>

<div class="h-screen flex flex-col bg-ink-900 text-ink-50 overflow-hidden" data-testid="loading">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div
    class="titlebar-drag h-11 px-4 border-b border-hairline bg-ink-870 flex items-center gap-2 shrink-0"
    style="padding-left: env(titlebar-area-x, 80px)"
    data-tauri-drag-region
    onmousedown={startWindowDrag}
  >
    <AppMark size={20} />
    <span class="text-sm">Easy Review</span>
  </div>
  <main class="flex-1 flex items-center justify-center p-8">
    <div class="max-w-md text-center">
      <div class="mx-auto mb-4 h-8 w-8 rounded-full border-2 border-ink-600 border-t-accent animate-spin"></div>
      <h1 class="text-base font-medium text-fg-1">Loading review...</h1>
      <p class="mt-2 text-sm text-fg-3">Waiting for the desktop backend to send the open tabs.</p>
    </div>
  </main>
</div>

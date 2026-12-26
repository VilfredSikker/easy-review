<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import ModalShell from "$lib/components/ui/ModalShell.svelte";

  interface Props {
    open: boolean;
    busy: boolean;
    error: string | null;
    onconfirm: () => void;
    onclose: () => void;
  }

  const { open, busy, error, onconfirm, onclose }: Props = $props();
</script>

<ModalShell {open} ariaLabel="Start a new journal" onClose={onclose} panelClass="left-1/2 top-[15vh] w-[min(420px,92vw)] -translate-x-1/2 rounded-lg border border-border bg-card shadow-2xl">
  <div class="flex flex-col gap-3 p-4 text-[13px]">
    <h2 class="m-0 text-[15px] font-semibold text-fg">Start a new journal?</h2>
    <p class="m-0 text-fg-2">The damaged journal is replaced by an empty one. Its history and undo snapshots are lost. Knowledge, memory, the map and setup stay as they are.</p>
    {#if error}<p class="m-0 text-error" role="alert">{error}</p>{/if}
    <div class="flex justify-end gap-2">
      <Button variant="ghost" disabled={busy} onclick={onclose}>Cancel</Button>
      <Button variant="danger" disabled={busy} onclick={onconfirm}>Start a new journal</Button>
    </div>
  </div>
</ModalShell>

<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import ModalShell from "$lib/components/ui/ModalShell.svelte";
  import type { SetupRunView } from "./activityModel";

  interface Props {
    view: SetupRunView | null;
    busy: boolean;
    error: string | null;
    onconfirm: () => void;
    onclose: () => void;
  }

  const { view, busy, error, onconfirm, onclose }: Props = $props();
</script>

<ModalShell open={view !== null} ariaLabel="Undo this setup run" onClose={onclose} panelClass="left-1/2 top-[15vh] w-[min(460px,92vw)] -translate-x-1/2 rounded-lg border border-border bg-card shadow-2xl">
  {#if view}
    <div class="flex flex-col gap-3 p-4 text-[13px]">
      <h2 class="m-0 text-[15px] font-semibold text-fg">Undo this setup run?</h2>
      <p class="m-0 text-fg-2">
        Only what is still as the run left it is put back.{view.restores.length > 0 ? ` Puts back: ${view.restores.join(", ")}.` : ""}
      </p>
      <div data-testid="undo-skipped">
        {#if view.skipped.length > 0}
          <p class="m-0 text-fg-3">Will be skipped:</p>
          <ul class="m-0 mt-1 pl-4 text-fg-2">
            {#each view.skipped as area (area.label)}
              <li>{area.label}: {area.reason}</li>
            {/each}
          </ul>
        {:else}
          <p class="m-0 text-fg-3">The journal shows no later change to what this run wrote. An edit made outside the app is still kept.</p>
        {/if}
      </div>
      {#if error}<p class="m-0 text-error" role="alert">{error}</p>{/if}
      <div class="flex justify-end gap-2">
        <Button variant="ghost" disabled={busy} onclick={onclose}>Cancel</Button>
        <Button variant="danger" disabled={busy} onclick={onconfirm}>Undo run</Button>
      </div>
    </div>
  {/if}
</ModalShell>

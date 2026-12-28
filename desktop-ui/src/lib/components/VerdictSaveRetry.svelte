<script lang="ts">
  import { app } from "$lib/stores/app.svelte";
  import Button from "$lib/components/ui/Button.svelte";

  interface Props {
    error: string;
    erDir: string;
    runId: string;
    onSaved?: () => void | Promise<void>;
  }

  const { error, erDir, runId, onSaved }: Props = $props();
  let saving = $state(false);

  async function save() {
    saving = true;
    try {
      await app.cmd("save_flow_verdicts", { erDir, runId }, { throwOnError: true });
      app.showToast("success", "Verdicts saved");
      await onSaved?.();
    } catch {
      return;
    } finally {
      saving = false;
    }
  }
</script>

<div class="flex items-start justify-between gap-2" role="alert">
  <p class="min-w-0 break-words text-[10px] text-risk-high">Verdicts were not saved: {error}</p>
  <Button size="sm" variant="secondary" disabled={saving} onclick={() => void save()}>
    {saving ? "Saving…" : "Save verdicts again"}
  </Button>
</div>

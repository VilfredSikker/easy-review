<script lang="ts">
  import { listReviewRevisions, readReviewJson } from "$lib/stores/annotationReads";
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { tabsResource } from "$lib/stores/tabsResource.svelte";
  import { copyToClipboard } from "$lib/clipboard";

  interface RevisionSummary {
    revision_id: string;
    created_at: string;
    scope: string;
    diff_hash: string;
    active: boolean;
    agents: string[];
  }

  const { onBack }: { onBack?: () => void } = $props();

  let revisions = $state<RevisionSummary[]>([]);
  let selectedRevisionId = $state<string>("");
  let lastRevisionsTab = $state(-1);

  const commands = $derived(pageView.current?.agent_commands ?? []);
  const log = $derived(pageView.current?.agent_log ?? []);

  async function loadRevisions() {
    revisions = await listReviewRevisions();
    const preferred = revisions.find((r) => r.active) ?? revisions[0];
    selectedRevisionId = preferred?.revision_id ?? "";
  }

  async function copyReviewJson() {
    try {
      const content = await readReviewJson();
      await copyToClipboard(content);
      app.showToast("success", `Copied findings JSON (${content.length} bytes)`);
    } catch {
      app.showToast("error", "No review found for the selected revision");
    }
  }

  $effect(() => {
    const tab = tabsResource.tabs.length > 0 ? tabsResource.active : -1;
    if (tab === lastRevisionsTab) return;
    lastRevisionsTab = tab;
    void loadRevisions();
  });
</script>

<div class="flex-1 min-w-0 overflow-hidden flex flex-col">
  <div class="h-10 px-4 border-b border-hairline bg-ink-870 flex items-center gap-2 text-sm">
    <span class="text-fg-2">Agent Output</span>
    {#if revisions.length > 0}
      <select bind:value={selectedRevisionId} class="ml-2 bg-bg border border-border rounded px-2 py-1 text-xs">
        {#each revisions as rev (rev.revision_id)}
          <option value={rev.revision_id}>{rev.active ? "active · " : ""}{rev.revision_id}</option>
        {/each}
      </select>
    {/if}
    <button type="button" class="ml-auto px-2 py-1 text-xs border border-border rounded hover:bg-hover" onclick={copyReviewJson}>
      Copy findings JSON
    </button>
    <button type="button" class="px-2 py-1 text-xs border border-border rounded hover:bg-hover" onclick={() => onBack?.()}>
      Back to diff
    </button>
  </div>

  <div class="flex-1 overflow-y-auto p-4 space-y-4">
    {#if commands.length === 0 && log.length === 0}
      <div class="text-sm text-muted">No agent output yet</div>
    {/if}
    {#if commands.length > 0}
      <div class="rounded border border-hairline bg-card p-3">
        <div class="text-xs text-fg-3 mb-2">Command status</div>
        {#each commands as cmd, i (i)}
          <div class="flex items-center text-xs font-mono mb-1">
            <span>{cmd.name}</span>
            <span class="ml-auto">{cmd.status}</span>
          </div>
        {/each}
      </div>
    {/if}
    {#if log.length > 0}
      <div class="rounded border border-hairline bg-card p-3">
        <div class="text-xs text-fg-3 mb-2">Log</div>
        {#each log as entry, i (i)}
          <div class="text-[11px] font-mono break-all">{entry.text}</div>
        {/each}
      </div>
    {/if}
  </div>
</div>

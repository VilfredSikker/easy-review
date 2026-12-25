<script lang="ts">
  import { getPrTab } from "$lib/pages/prTab";

  const prTab = getPrTab();
  const view = $derived(prTab.state.kind === "open" ? prTab.state.view : null);
</script>

<div class="h-8 px-3 flex items-center gap-2 border-b border-hairline shrink-0 text-xs" data-testid="pr-page-diff">
  <span class="font-medium text-fg">Diff</span>
  <span class="text-fg-3">{view?.total_count ?? 0} files</span>
</div>

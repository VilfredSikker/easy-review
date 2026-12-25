<script lang="ts">
  import { getPrTab } from "$lib/pages/prTab";

  const prTab = getPrTab();
  const tour = $derived(prTab.state.kind === "open" ? prTab.state.view.tour : undefined);
</script>

<div class="h-8 px-3 flex items-center gap-2 border-b border-hairline shrink-0 text-xs" data-testid="pr-page-tour">
  <span class="font-medium text-fg">{tour?.title || "Tour"}</span>
  <span class="text-fg-3">{tour?.pillars.length ?? 0} pillars</span>
</div>

<script lang="ts">
  import type { RepoPage } from "$lib/nav/routes";
  import { pageLabel } from "$lib/repoHomeModel";

  const { page }: { page: RepoPage } = $props();
  const label = $derived(pageLabel(page));
</script>

<div class="min-h-0 flex-1 overflow-auto p-6" role="tabpanel" aria-label={label} data-testid="repo-home-panel-{page}">
  <p class="m-0 text-[13px] text-muted">{label} is not built yet.</p>
</div>

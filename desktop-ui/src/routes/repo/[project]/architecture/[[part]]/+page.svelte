<script lang="ts">
  import { getBackend } from "$lib/backend/backend";
  import { getRepoHome } from "$lib/repoHome/repoHomeData";
  import ArchitecturePage from "$lib/components/repoHome/architecture/ArchitecturePage.svelte";
  import { ArchView } from "$lib/components/repoHome/architecture/archView.svelte";

  const home = getRepoHome();
  const view = new ArchView(getBackend(), () => ({ remote: home.project?.remote ?? null, root: home.root }));
</script>

<ArchitecturePage {view} />

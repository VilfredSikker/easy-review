<script lang="ts">
  import { page } from "$app/state";
  import { getBackend } from "$lib/backend/backend";
  import MemoryPage from "$lib/components/repoHome/memory/MemoryPage.svelte";
  import { parseShow, type MemoryShow } from "$lib/components/repoHome/memory/memoryPageModel";
  import { getNavigator } from "$lib/nav/navigator";
  import type { MemoryEdit } from "$lib/protocol/generated/MemoryEdit";
  import type { MemoryProposalAction } from "$lib/protocol/generated/MemoryProposalAction";
  import { getRepoHome } from "$lib/repoHome/repoHomeData";
  import { app } from "$lib/stores/app.svelte";
  import { memoryKey } from "$lib/stores/memoryWrites";

  const backend = getBackend();
  const nav = getNavigator();
  const home = getRepoHome();

  const remote = $derived(home.project?.remote ?? null);
  const memory = $derived.by(() => {
    const held = remote ? backend.resources.read(memoryKey(remote))?.value : undefined;
    return held?.kind === "memory" ? held : null;
  });
  const show = $derived(parseShow(page.url.searchParams.get("show")));

  function showOnly(next: MemoryShow) {
    const project = home.project?.id;
    if (project === undefined) return;
    nav.go({ to: "repo", project, page: "memory", show: next === "waiting" ? undefined : next }, { replace: true });
  }

  async function send(command: string, args: Record<string, unknown>): Promise<boolean> {
    try {
      await app.cmd(command, { remote, ...args }, { throwOnError: true });
      return true;
    } catch {
      return false;
    }
  }

  const edit = (change: MemoryEdit) => send("edit_memory", { edit: change });
  const decide = (action: MemoryProposalAction) => send("memory_proposal", { action });
</script>

{#if remote === null}
  <p class="m-0 p-6 text-[13px] text-muted" data-testid="repo-home-panel-memory">Memory needs a GitHub repository.</p>
{:else}
  {#key remote}
    <MemoryPage {memory} {show} onshow={showOnly} onedit={edit} ondecide={decide} />
  {/key}
{/if}

<script lang="ts">
  import { getNavigator } from "$lib/nav/navigator";
  import { openSettings } from "$lib/nav/entryPoints";
  import ModalShell from "$lib/components/ui/ModalShell.svelte";
  import RepoSetupView from "$lib/components/RepoSetupView.svelte";
  import { untrack } from "svelte";
  import { activeRepoRoot, activeRepoSetup } from "$lib/stores/activeRepoSetup";
  import { getRepoSetupPanel } from "$lib/repoSetupPanel.svelte";
  import { tasksAdapter } from "$lib/stores/tasksResource.svelte";
  import { progressLines } from "$lib/repoSetup";
  import type { AgentLogEntry } from "$lib/pageTypes";

  const nav = getNavigator();
  const panel = getRepoSetupPanel();
  const setups = activeRepoSetup();
  const root = $derived(activeRepoRoot());
  const setup = $derived(setups.setup);
  let hidden = $state<string | null>(null);
  const offered = $derived(Boolean(setup?.offer) && setup?.root !== hidden);
  const open = $derived(panel.open || offered);
  const runningId = $derived(setup?.status === "running" ? setup.taskId : null);

  let log = $state<AgentLogEntry[]>([]);

  $effect(() => {
    const id = runningId;
    if (!id) return;
    return untrack(() => tasksAdapter.follow(id, true, (lines) => (log = lines)));
  });

  const progress = $derived(progressLines(log));

  function later() {
    if (setup?.offer) {
      hidden = setup.root;
      void setups.dismiss();
    }
    panel.open = false;
  }

  async function start() {
    panel.open = true;
    log = [];
    await setups.start();
  }

  function accept() {
    void setups.accept();
    panel.open = false;
  }

  function editRules() {
    accept();
    void openSettings(nav, "risk-rules");
  }
</script>

{#key root}
  <span hidden {@attach () => untrack(() => setups.check())}></span>
{/key}

<ModalShell
  {open}
  ariaLabel="Repo setup"
  onClose={later}
  focusSelector="[data-rs-focus]"
  dataModal="repo-setup"
  backdropClass="fixed inset-0 z-[240] bg-bg/55"
  panelClass="left-1/2 -translate-x-1/2 top-[12vh] w-[560px] max-w-[calc(100vw-2rem)] rounded-xl bg-card border border-border shadow-2xl overflow-hidden"
>
  <RepoSetupView {setup} {progress} onstart={start} onlater={later} onaccept={accept} oneditrules={editRules} />
</ModalShell>

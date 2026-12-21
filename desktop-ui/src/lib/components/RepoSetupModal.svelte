<script lang="ts">
  import ModalShell from "$lib/components/ui/ModalShell.svelte";
  import RepoSetupView from "$lib/components/RepoSetupView.svelte";
  import { app } from "$lib/stores/app.svelte";
  import { closeRepoSetup, openRepoSetup, repoSetupPanel, repoSetupResource } from "$lib/stores/repoSetupResource.svelte";
  import { tasksAdapter } from "$lib/stores/tasksResource.svelte";
  import { progressLines } from "$lib/repoSetup";
  import type { AgentLogEntry } from "$lib/pageTypes";

  const setup = $derived(repoSetupResource.setup);
  const open = $derived(repoSetupPanel.open || (setup?.offer ?? false));
  const runningId = $derived(setup?.status === "running" ? setup.taskId : null);

  let log = $state<AgentLogEntry[]>([]);

  $effect(() => {
    const id = runningId;
    if (!id) return;
    return tasksAdapter.follow(id, true, (lines) => (log = lines));
  });

  const progress = $derived(progressLines(log));

  function later() {
    if (setup?.offer) void repoSetupResource.dismiss();
    closeRepoSetup();
  }

  async function start() {
    openRepoSetup();
    log = [];
    await repoSetupResource.start();
  }

  function accept() {
    void repoSetupResource.accept();
    closeRepoSetup();
  }

  function editRules() {
    accept();
    app.openSettings("risk-rules");
  }
</script>

<ModalShell
  {open}
  ariaLabel="Repo setup"
  onClose={later}
  focusSelector="[data-rs-primary]"
  dataModal="repo-setup"
  backdropClass="fixed inset-0 z-[240] bg-bg/55"
  panelClass="left-1/2 -translate-x-1/2 top-[12vh] w-[560px] max-w-[calc(100vw-2rem)] rounded-xl bg-card border border-border shadow-2xl overflow-hidden"
>
  <RepoSetupView {setup} {progress} onstart={start} onlater={later} onaccept={accept} oneditrules={editRules} />
</ModalShell>

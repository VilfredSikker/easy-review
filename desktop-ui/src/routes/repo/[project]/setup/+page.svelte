<script lang="ts">
  import { untrack } from "svelte";
  import { getBackend } from "$lib/backend/backend";
  import { getNavigator } from "$lib/nav/navigator";
  import { getRepoHome } from "$lib/repoHome/repoHomeData";
  import SetupPage from "$lib/components/repoHome/setup/SetupPage.svelte";
  import { progressLines } from "$lib/repoSetup";
  import { app } from "$lib/stores/app.svelte";
  import { RepoSetupAdapter } from "$lib/stores/repoSetupAdapter";
  import { tasksAdapter } from "$lib/stores/tasksResource.svelte";
  import type { AgentLogEntry } from "$lib/pageTypes";

  const nav = getNavigator();
  const home = getRepoHome();
  const setups = new RepoSetupAdapter({
    store: getBackend().resources,
    root: () => home.root,
    report: (message) => app.showToast("error", message),
  });

  const setup = $derived(setups.setup);
  const runningId = $derived(setup?.status === "running" ? setup.taskId : null);
  const remote = $derived(home.project?.remote ?? "");

  let log = $state<{ id: string; lines: AgentLogEntry[] }>({ id: "", lines: [] });
  const progress = $derived(log.id === runningId ? progressLines(log.lines) : []);

  const follow = (id: string) => () => untrack(() => tasksAdapter.follow(id, true, (lines) => (log = { id, lines })));
</script>

{#if runningId}
  {#key runningId}
    <span hidden {@attach follow(runningId)}></span>
  {/key}
{/if}

<SetupPage
  {setup}
  {progress}
  local={home.root !== ""}
  perRepo={remote !== ""}
  rulesHref={nav.href({ to: "settings", section: "risk-rules" })}
  architectureHref={nav.href({ to: "repo", project: home.project?.id ?? "", page: "architecture" })}
  onstart={() => {
    log = { id: "", lines: [] };
    void setups.start();
  }}
  ondismiss={() => void setups.dismiss()}
  onaccept={() => void setups.accept()}
  oneditrules={() => void nav.go({ to: "settings", section: "risk-rules" })}
  onsave={(patch) => setups.setSettings(remote, patch)}
  onreadagain={() => void setups.readFeedback()}
/>

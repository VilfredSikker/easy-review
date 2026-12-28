<script lang="ts">
  import RepoSetupView from "$lib/components/RepoSetupView.svelte";
  import type { RepoSetup } from "$lib/protocol/generated/RepoSetup";
  import type { RepoSetupSettingsPatch } from "$lib/protocol/generated/RepoSetupSettingsPatch";
  import GithubFeedback from "./GithubFeedback.svelte";
  import LastRun from "./LastRun.svelte";
  import SuggestAgain from "./SuggestAgain.svelte";
  import { instructionRows, profileRows } from "./setupModel";

  interface Props {
    setup: RepoSetup | null;
    progress: string[];
    local: boolean;
    perRepo: boolean;
    rulesHref: string;
    architectureHref: string;
    onstart: () => void;
    onreadagain: () => void;
    ondismiss: () => void;
    onaccept: () => void;
    oneditrules: () => void;
    onsave: (patch: Partial<RepoSetupSettingsPatch>) => Promise<boolean>;
  }

  const {
    setup,
    progress,
    local,
    perRepo,
    rulesHref,
    architectureHref,
    onstart,
    onreadagain,
    ondismiss,
    onaccept,
    oneditrules,
    onsave,
  }: Props = $props();

  const summary = $derived(setup?.summary ?? null);
  const settled = $derived(setup?.status === "current" && setup.plan?.unchanged === true);
  const rows = $derived(instructionRows(setup?.instructions ?? [], setup?.status !== "never_set_up"));
  const profile = $derived(summary ? profileRows(summary) : []);

  const CARD = "grid content-start gap-3 rounded-[10px] border border-line bg-surface px-5 py-4";
  const HEADING = "m-0 text-[15px] font-semibold text-fg";
</script>

<div class="min-h-0 flex-1 overflow-auto p-6" role="tabpanel" aria-label="Setup" data-testid="repo-home-panel-setup">
  {#if !local}
    <p class="m-0 text-[13px] text-muted">Setup reads a local checkout. This project has none.</p>
  {:else}
    <div class="flex flex-col gap-5">
      {#if setup && !settled}
        <section class="overflow-hidden rounded-[10px] border border-line bg-surface" aria-label="Run setup">
          <RepoSetupView
            {setup}
            {progress}
            {onstart}
            onlater={setup.offer ? ondismiss : undefined}
            onaccept={setup.status === "done" ? onaccept : undefined}
            {oneditrules}
          />
        </section>
      {/if}

      <div class="flex flex-wrap items-start gap-5">
        <div class="min-w-0 flex-[1_1_600px]">
          <LastRun
            run={setup?.lastRun ?? null}
            {architectureHref}
            running={setup?.status === "running"}
            {onreadagain}
          />
        </div>
        <div class="flex min-w-0 flex-[1_1_340px] flex-col gap-5">
          <section class={CARD} aria-label="Instruction files">
            <h2 class={HEADING}>Instruction files</h2>
            <ul class="m-0 grid list-none gap-2 p-0">
              {#each rows as row (row.path)}
                <li class="flex justify-between gap-3 text-[12px]">
                  <span class="min-w-0 truncate font-mono text-fg-2">{row.path}</span>
                  <span class="shrink-0 font-medium {row.tone}">{row.label}</span>
                </li>
              {:else}
                <li class="text-[13px] text-muted">None found yet.</li>
              {/each}
            </ul>
          </section>
          <section class={CARD} aria-label="Repo profile">
            <h2 class={HEADING}>Repo profile</h2>
            <dl class="m-0 grid grid-cols-[auto_minmax(0,1fr)] gap-x-3 gap-y-2 text-[13px]">
              {#each profile as row (row.label)}
                <dt class="text-fg-3">{row.label}</dt>
                <dd class="m-0 text-right text-fg">{row.value}</dd>
              {:else}
                <dt class="col-span-2 text-muted">Setup has not written a profile.</dt>
              {/each}
            </dl>
            <a class="text-[13px] text-accent" href={rulesHref} data-testid="setup-risk-rules">
              Risk rules{summary ? ` (${summary.riskRules.length})` : ""}
            </a>
          </section>
        </div>
      </div>

      {#if setup?.settings}
        <SuggestAgain settings={setup.settings} {perRepo} {onsave} />
        <GithubFeedback settings={setup.settings} {onsave} />
      {/if}
    </div>
  {/if}
</div>

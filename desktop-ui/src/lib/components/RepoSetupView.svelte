<script lang="ts">
  import type { RepoSetup } from "$lib/protocol/generated/RepoSetup";
  import RiskTierPill from "$lib/components/settings/RiskTierPill.svelte";
  import { agentCalls, canStart, changedFiles, focusTarget, githubReads, readsLine, setupPane, setupRowDescription, setupTitle } from "$lib/repoSetup";

  interface Props {
    setup: RepoSetup | null;
    progress: string[];
    onstart: () => void;
    onlater?: () => void;
    onaccept?: () => void;
    oneditrules: () => void;
  }

  const { setup, progress, onstart, onlater, onaccept, oneditrules }: Props = $props();

  const pane = $derived(setupPane(setup));
  const plan = $derived(setup?.plan ?? null);
  const summary = $derived(setup?.summary ?? null);
  const changed = $derived(plan ? changedFiles(plan) : []);
  const reads = $derived(plan ? githubReads(plan) : null);
  const profileRows = $derived(
    summary
      ? [
          { label: "Languages", value: summary.languages.join(", ") },
          { label: "Frameworks", value: summary.frameworks.join(", ") },
          { label: "Build", value: summary.buildCommands.join(" · ") },
          { label: "Test", value: summary.testCommands.join(" · ") },
        ].filter((row) => row.value.length > 0)
      : [],
  );
  const title = $derived(setupTitle(pane, setup));
  const focus = $derived(focusTarget(pane));
</script>

<div class="grid gap-2.5 px-4 pt-3.5 pb-3 text-[12px]" data-repo-setup={pane}>
  <div class="flex items-baseline gap-2 min-w-0">
    <span class="text-[14px] font-semibold text-fg">{title}</span>
    {#if plan}
      <span class="font-mono text-[11px] text-muted truncate">{plan.repo}</span>
    {/if}
  </div>

  {#if pane === "offer" && plan}
    <p class="text-fg-2 leading-snug">
      Reads {readsLine(plan)} and writes the repo profile, risk rules and setup memory entries.
    </p>
    <div class="flex items-center gap-2">
      <span class="px-1.5 py-0.5 rounded bg-warning/15 text-warning font-mono text-[11px]">{agentCalls(plan)}</span>
      {#if reads}<span class="font-mono text-[11px] text-fg-3" data-testid="setup-github-reads">{reads}</span>{/if}
      <span class="text-muted">Nothing runs until you start it.</span>
    </div>
    {#if changed.length > 0}
      <ul class="grid gap-0.5 font-mono text-[11px]" aria-label="Changed instruction files">
        {#each changed as file (file.mark + file.path)}
          <li class="truncate"><span class={file.tone}>{file.mark}</span> <span class="text-fg-2">{file.path}</span></li>
        {/each}
      </ul>
    {:else if plan.instructionFiles.length > 0}
      <ul class="grid gap-0.5 font-mono text-[11px] text-fg-3 max-h-28 overflow-y-auto" aria-label="Instruction files">
        {#each plan.instructionFiles as path (path)}
          <li class="truncate">{path}</li>
        {/each}
      </ul>
    {/if}
    {#if plan.leftOut.length > 0}
      <p class="text-warning text-[11px]">Past the size cap, not read: {plan.leftOut.join(", ")}</p>
    {/if}
  {:else if pane === "progress"}
    <div class="flex items-center gap-2 text-fg-2">
      <span class="w-1.5 h-1.5 rounded-full bg-action animate-pulse" aria-hidden="true"></span>
      <span>Running as a setup task. You can close this; it keeps going.</span>
    </div>
    <ol class="grid gap-0.5 font-mono text-[11px] text-fg-3 max-h-40 overflow-y-auto" aria-label="Setup progress">
      {#each progress as line, i (i)}
        <li class="truncate {i === progress.length - 1 ? 'text-fg' : ''}">{line}</li>
      {:else}
        <li class="text-muted">Waiting for an agent slot…</li>
      {/each}
    </ol>
  {:else if pane === "summary" && summary}
    {#if profileRows.length > 0}
      <dl class="grid grid-cols-[72px_minmax(0,1fr)] gap-x-2 gap-y-0.5">
        {#each profileRows as row (row.label)}
          <dt class="text-muted">{row.label}</dt>
          <dd class="text-fg-2 font-mono text-[11px] truncate">{row.value}</dd>
        {/each}
      </dl>
    {/if}
    <section class="grid gap-1" aria-label="Memory entries">
      <div class="flex items-baseline gap-2">
        <span class="text-[11px] uppercase tracking-wide text-muted">Memory</span>
        <span class="text-[11px] text-fg-3">{summary.memory.length} from {summary.instructionFiles.length} files · read-only here</span>
      </div>
      <ul class="grid gap-0.5 max-h-40 overflow-y-auto">
        {#each summary.memory as entry (entry.file + entry.ruleKey)}
          <li class="grid grid-cols-[minmax(0,1fr)_auto] gap-2 {entry.enabled ? 'text-fg-2' : 'text-muted line-through'}">
            <span class="truncate">{entry.text}</span>
            <span class="font-mono text-[10.5px] text-muted truncate max-w-[180px]">{entry.file}</span>
          </li>
        {:else}
          <li class="text-muted">No memory entries.</li>
        {/each}
      </ul>
    </section>
    <section class="grid gap-1" aria-label="Risk rules">
      <div class="flex items-baseline gap-2">
        <span class="text-[11px] uppercase tracking-wide text-muted">Risk rules</span>
        <span class="text-[11px] text-fg-3">{summary.riskRules.length} for {summary.rulesKey}{summary.riskDefault ? ` · default ${summary.riskDefault}` : ""}</span>
      </div>
      <ul class="grid gap-0.5 max-h-32 overflow-y-auto">
        {#each summary.riskRules as rule (rule.pattern)}
          <li class="grid grid-cols-[minmax(0,1fr)_64px] gap-2 items-center">
            <span class="font-mono text-[11px] text-fg-2 truncate" title={rule.label ?? rule.pattern}>{rule.pattern}</span>
            <RiskTierPill tier={rule.tier} />
          </li>
        {:else}
          <li class="text-muted">No risk rules.</li>
        {/each}
      </ul>
    </section>
  {:else if pane === "failed"}
    <p class="text-error leading-snug break-words">{setup?.reason ?? "Repo setup failed."}</p>
    <p class="text-muted">The profile, risk rules and memory keep what they had before the run.</p>
  {:else}
    <p class="text-muted">{setupRowDescription(setup)}</p>
    {#if setup?.detail}
      <p class="font-mono text-[11px] text-fg-3 break-words">{setup.detail}</p>
    {/if}
  {/if}
</div>

<div class="flex justify-end gap-2 px-3.5 py-2.5 border-t border-hairline bg-bg">
  {#if pane === "summary"}
    <button type="button" onclick={oneditrules} class="px-3 py-1.5 rounded-md border border-border text-[12px] text-fg-2 hover:bg-hover">
      Edit risk rules
    </button>
    {#if canStart(setup) && plan && !plan.unchanged}
      <button type="button" onclick={onstart} class="px-3 py-1.5 rounded-md border border-border text-[12px] text-fg-2 hover:bg-hover">
        Run again · {agentCalls(plan)}
      </button>
    {/if}
    {#if onaccept}
      <button type="button" data-rs-focus={focus === "accept" || undefined} onclick={onaccept} class="px-3 py-1.5 rounded-md bg-accent text-on-accent text-[12px] font-medium hover:bg-accent-hover">
        Accept
      </button>
    {/if}
  {:else if pane === "progress"}
    {#if onlater}
    <button type="button" data-rs-focus={focus === "hide" || undefined} onclick={onlater} class="px-3 py-1.5 rounded-md border border-border text-[12px] text-fg-2 hover:bg-hover">
      Hide <span class="font-mono text-[10.5px] text-muted">esc</span>
    </button>
    {/if}
  {:else}
    {#if onlater}
    <button type="button" data-rs-focus={focus === "later" || undefined} onclick={onlater} class="px-3 py-1.5 rounded-md text-[12px] text-fg-3 hover:bg-hover hover:text-fg">
      {pane === "offer" ? "Not now" : "Close"} <span class="font-mono text-[10.5px] text-muted">esc</span>
    </button>
    {/if}
    {#if canStart(setup) && plan}
      <button type="button" data-rs-start onclick={onstart} class="px-3 py-1.5 rounded-md bg-accent text-on-accent text-[12px] font-medium hover:bg-accent-hover">
        {pane === "failed" ? "Run again" : "Run setup"} · {agentCalls(plan)}
      </button>
    {/if}
  {/if}
</div>

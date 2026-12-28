<script lang="ts">
  import { tick } from "svelte";
  import type { ReviewSettingsChange } from "$lib/stores/projectsAdapter";
  import type { ProjectView } from "$lib/pageTypes";
  import SettingsSection from "./SettingsSection.svelte";
  import SettingsRow from "./SettingsRow.svelte";
  import SettingsButton from "./SettingsButton.svelte";
  import Switch from "./Switch.svelte";
  import { INPUT_CLASS } from "./settingsModel";
  import { PROJECT_ROWS } from "./settingsSearch";
  import {
    globProblem,
    ignoreSuggestions,
    literalGlobWarning,
    projectLocation,
    saveTracker,
    sizeLimitCommit,
    type SaveState,
  } from "./projectSettings";

  interface Props {
    project: ProjectView;
    onpatch: (patch: ReviewSettingsChange) => Promise<void>;
  }

  const { project, onpatch }: Props = $props();

  let saveState = $state<SaveState>("idle");
  const tracker = saveTracker((state) => (saveState = state));
  let addGlob = $state("");
  let globError = $state<string | null>(null);
  let limitError = $state<string | null>(null);
  let limitOpening = $state(false);
  let limitInput = $state<HTMLInputElement | null>(null);

  const where = $derived(projectLocation(project));
  const maxDiffKb = $derived(project.auto_triage_max_diff_kb ?? 0);
  const ignoreGlobs = $derived(project.review_ignore_globs ?? []);
  const suggestions = $derived(ignoreSuggestions(ignoreGlobs));
  const addWarning = $derived(literalGlobWarning(addGlob));
  const addHint = $derived.by(() => {
    if (globError) return `glob-error-${project.id}`;
    return addWarning ? `glob-warning-${project.id}` : undefined;
  });
  const limitOn = $derived(maxDiffKb > 0 || limitOpening);
  let limitText = $derived(maxDiffKb === 0 ? "" : String(maxDiffKb));

  $effect(() => () => tracker.dispose());

  function save(patch: ReviewSettingsChange): Promise<boolean> {
    return tracker.run(() => onpatch(patch));
  }

  async function setLimitOn(on: boolean) {
    limitError = null;
    if (on) {
      limitOpening = true;
      await tick();
      limitInput?.focus();
      return;
    }
    limitOpening = false;
    limitText = "";
    if (maxDiffKb !== 0) await save({ autoTriageMaxDiffKb: 0 });
  }

  function commitLimit() {
    const result = sizeLimitCommit(limitText, maxDiffKb);
    if (result.kind === "invalid") {
      limitError = result.message;
      return;
    }
    limitError = null;
    if (result.kb === 0) limitOpening = false;
    if (result.kind === "set") void save({ autoTriageMaxDiffKb: result.kb });
  }

  async function addIgnore(glob: string) {
    const trimmed = glob.trim();
    if (!trimmed) return;
    globError = globProblem(trimmed, ignoreGlobs);
    if (globError) return;
    if (await save({ reviewIgnoreGlobAdd: trimmed })) {
      if (addGlob.trim() === trimmed) addGlob = "";
    }
  }
</script>

<SettingsSection title={project.name} keywords={[where.full, project.remote ?? ""].filter(Boolean)}>
  {#snippet subtitle()}
    <p class="m-0 flex items-baseline gap-2 min-w-0 text-[11.5px]">
      {#if where.full && !(where.remoteOnly && where.short === project.name)}
        <span class="min-w-0 truncate [direction:rtl] text-left font-mono text-fg-3" title={where.full}><bdi>{where.short}</bdi></span>
      {/if}
      {#if where.remoteOnly}
        <span class="shrink-0 text-muted">Remote only, no local clone</span>
      {:else if !where.full}
        <span class="text-muted">No location recorded</span>
      {/if}
    </p>
  {/snippet}
  {#snippet aside()}
    <span aria-live="polite">
      {#if saveState === "saving"}
        Saving…
      {:else if saveState === "saved"}
        <span class="text-success">Saved</span>
      {:else if saveState === "failed"}
        <span class="text-error">Not saved. Try again.</span>
      {/if}
    </span>
  {/snippet}

  {#if project.remote}
    <SettingsRow {...PROJECT_ROWS.sizeLimit}>
      <div class="flex flex-col items-end gap-1">
        <div class="flex items-center gap-2">
          <Switch checked={limitOn} label="Limit pull request size" onchange={(on) => void setLimitOn(on)} />
          {#if limitOn}
            <label
              class="inline-flex items-center h-7 rounded-[7px] border bg-bg focus-within:border-accent/60 {limitError
                ? 'border-error/70'
                : 'border-border'}"
            >
              <input
                bind:this={limitInput}
                type="text"
                inputmode="numeric"
                autocomplete="off"
                class="w-[64px] h-full pl-2 bg-transparent text-right font-mono text-xs text-fg outline-none placeholder:text-muted"
                aria-label="Size limit in KB"
                aria-invalid={!!limitError}
                aria-describedby={limitError ? `limit-error-${project.id}` : undefined}
                placeholder="500"
                bind:value={limitText}
                onblur={commitLimit}
                onkeydown={(e) => {
                  e.stopPropagation();
                  if (e.key === "Enter") e.currentTarget.blur();
                }}
              />
              <span class="pl-1 pr-2 text-xs text-muted" aria-hidden="true">KB</span>
            </label>
          {:else}
            <span class="w-[68px] text-xs text-fg-3">No limit</span>
          {/if}
        </div>
        {#if limitError}
          <p id="limit-error-{project.id}" class="m-0 text-xs text-error">{limitError}</p>
        {/if}
      </div>
    </SettingsRow>
  {:else}
    <SettingsRow {...PROJECT_ROWS.sizeLimitNoRemote} />
  {/if}

  <SettingsRow {...PROJECT_ROWS.ignore} keywords={[...PROJECT_ROWS.ignore.keywords, ...ignoreGlobs]} layout="col">
    {#if ignoreGlobs.length > 0}
      <ul class="w-full -mx-1.5 grid" aria-label="Ignored paths">
        {#each ignoreGlobs as glob, index (glob + index)}
          {@const literal = literalGlobWarning(glob)}
          <li class="group flex items-center gap-2 h-[26px] pl-1.5 rounded-[5px] font-mono text-xs text-fg-2 hover:bg-hover">
            <span class="flex-1 truncate" title={glob}>{glob}</span>
            {#if literal}
              <span class="shrink-0 font-sans text-[11px] text-warning" title={literal}>Literal</span>
            {/if}
            <button
              type="button"
              class="w-[26px] h-[26px] grid place-items-center rounded-[5px] text-[15px] leading-none text-fg-3 outline-none hover:text-risk-high focus-visible:ring-2 focus-visible:ring-accent/40"
              aria-label="Stop ignoring {glob}"
              title="Remove"
              onclick={() => void save({ reviewIgnoreGlobRemove: index })}
            >×</button>
          </li>
        {/each}
      </ul>
    {:else}
      <p class="m-0 text-xs text-fg-3">No patterns. Reviewers see every changed file.</p>
    {/if}
    <form
      class="flex w-full gap-2"
      onsubmit={(e) => {
        e.preventDefault();
        void addIgnore(addGlob);
      }}
    >
      <input
        type="text"
        class={INPUT_CLASS}
        aria-label="Pattern to ignore"
        aria-invalid={!!globError}
        aria-describedby={addHint}
        placeholder="*.lock, dist/**, **/*.pem, or a file name"
        bind:value={addGlob}
        oninput={() => (globError = null)}
        onkeydown={(e) => e.stopPropagation()}
      />
      <SettingsButton type="submit" disabled={!addGlob.trim()}>Add</SettingsButton>
    </form>
    {#if globError}
      <p id="glob-error-{project.id}" class="m-0 -mt-1 text-xs text-error">{globError}</p>
    {:else if addWarning}
      <p id="glob-warning-{project.id}" class="m-0 -mt-1 text-xs text-warning">{addWarning}</p>
    {/if}
    {#if suggestions.length > 0}
      <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Common noise to ignore">
        <span class="mr-0.5 text-xs text-muted">Common noise</span>
        {#each suggestions as suggestion (suggestion.glob)}
          <button
            type="button"
            class="h-[22px] px-1.5 rounded-[5px] border border-dashed border-border font-mono text-[11px] text-fg-3 outline-none transition-colors hover:border-fg-3 hover:text-fg focus-visible:ring-2 focus-visible:ring-accent/40"
            title={suggestion.hint}
            aria-label="Ignore {suggestion.glob}: {suggestion.hint}"
            onclick={() => void addIgnore(suggestion.glob)}
          ><span class="text-muted" aria-hidden="true">+</span> {suggestion.glob}</button>
        {/each}
      </div>
    {/if}
  </SettingsRow>
</SettingsSection>

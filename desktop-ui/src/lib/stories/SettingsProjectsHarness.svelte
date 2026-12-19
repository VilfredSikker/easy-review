<script lang="ts">
  import { untrack } from "svelte";
  import type { ProjectView } from "$lib/pageTypes";
  import type { ReviewSettingsChange } from "$lib/stores/projectsAdapter";
  import ProjectsSettings from "$lib/components/settings/ProjectsSettings.svelte";
  import { SETTINGS_TABS } from "$lib/components/settings/settingsModel";
  import { provideSettingsQuery } from "$lib/components/settings/settingsContext";

  interface Props {
    projects: ProjectView[];
    query?: string;
    failing?: boolean;
  }

  const { projects: initial, query = "", failing = false }: Props = $props();

  let projects = $state(untrack(() => structuredClone($state.snapshot(initial)) as ProjectView[]));
  const tab = SETTINGS_TABS.find((t) => t.id === "projects") ?? SETTINGS_TABS[0];

  provideSettingsQuery(() => query);

  async function onpatch(projectId: string, change: ReviewSettingsChange): Promise<void> {
    await new Promise((resolve) => setTimeout(resolve, 120));
    if (failing) throw new Error("not saved");
    projects = projects.map((p) => {
      if (p.id !== projectId) return p;
      const globs = [...(p.review_ignore_globs ?? [])];
      if (change.reviewIgnoreGlobAdd) globs.push(change.reviewIgnoreGlobAdd);
      if (change.reviewIgnoreGlobRemove != null) globs.splice(change.reviewIgnoreGlobRemove, 1);
      return {
        ...p,
        review_ignore_globs: globs,
        auto_triage_max_diff_kb: change.autoTriageMaxDiffKb ?? p.auto_triage_max_diff_kb,
      };
    });
  }
</script>

<div
  class="grid grid-cols-1 grid-rows-[auto_minmax(0,1fr)] min-[880px]:grid-cols-[230px_minmax(0,1fr)] min-[880px]:grid-rows-1 w-full min-h-screen bg-bg text-fg"
>
  <aside
    class="flex flex-row flex-wrap min-[880px]:flex-col gap-0.5 px-2.5 py-3.5 border-b min-[880px]:border-b-0 min-[880px]:border-r border-line"
    aria-label="Settings sections"
  >
    {#each SETTINGS_TABS as item (item.id)}
      {@const on = item.id === "projects"}
      <span
        class="flex items-center gap-2.5 px-2.5 py-[7px] rounded-[7px] text-[13px] font-medium {on
          ? 'bg-hover text-fg ring-1 ring-inset ring-line'
          : 'text-fg-3'}"
      >
        <span class="w-[18px] text-center text-xs font-mono {on ? 'text-accent' : 'text-muted'}" aria-hidden="true">{item.icon}</span>
        {item.label}
      </span>
    {/each}
  </aside>
  <div class="max-w-[760px] w-full mx-auto px-7 pt-7 pb-12">
    <h2 class="m-0 text-[22px] font-semibold tracking-[-.015em]">{tab.label}</h2>
    <p class="mt-1 mb-6 text-[13px] text-fg-3">{tab.blurb}</p>
    <ProjectsSettings {projects} {onpatch} />
    <p class="min-[880px]:hidden mt-2 text-[11px] text-muted">Settings are saved automatically to managed app data.</p>
  </div>
</div>

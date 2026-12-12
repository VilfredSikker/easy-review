<script lang="ts">
  import { tick } from "svelte";
  import type { ReviewSettingsChange } from "$lib/stores/projectsAdapter";
  import type { ProjectView } from "$lib/pageTypes";
  import ProjectSettingsCard from "./ProjectSettingsCard.svelte";
  import { INPUT_CLASS } from "./settingsModel";
  import { pickedProject, projectFacts, projectLocation, projectOptionLabel, stepProject } from "./projectSettings";

  interface Props {
    projects: ProjectView[];
    onpatch: (projectId: string, patch: ReviewSettingsChange) => Promise<void>;
  }

  const { projects, onpatch }: Props = $props();

  let picked = $state<string | null>(null);
  let listEl = $state<HTMLUListElement | null>(null);
  const current = $derived(pickedProject(projects, picked));

  async function onListKey(e: KeyboardEvent) {
    if (!current) return;
    const next = stepProject(projects, current.id, e.key);
    if (next === null) return;
    e.preventDefault();
    e.stopPropagation();
    picked = next;
    await tick();
    listEl?.querySelector<HTMLElement>('[aria-selected="true"]')?.focus();
  }
</script>

{#if !current}
  <div class="border border-dashed border-border rounded-[10px] px-6 py-10 text-center">
    <p class="text-[13px] text-fg-3 mb-1">No projects yet</p>
    <p class="text-xs text-muted">Open a repo from the sidebar and it shows up here.</p>
  </div>
{:else}
  <div class="@container">
    <div class="grid grid-cols-1 gap-y-4 {projects.length > 1 ? '@[600px]:grid-cols-[208px_minmax(0,1fr)] @[600px]:gap-x-5' : ''}">
      {#if projects.length > 1}
        <label class="@[600px]:hidden flex items-center gap-2.5 text-[13px] font-medium text-fg">
          Project
          <select
            class="{INPUT_CLASS} font-sans text-[13px] [color-scheme:dark]"
            value={current.id}
            onchange={(e) => (picked = e.currentTarget.value)}
            onkeydown={(e) => e.stopPropagation()}
          >
            {#each projects as project (project.id)}
              <option value={project.id}>{projectOptionLabel(project)}{project.is_active ? ", open now" : ""}</option>
            {/each}
          </select>
        </label>

        <ul
          bind:this={listEl}
          role="listbox"
          aria-label="Projects"
          aria-orientation="vertical"
          class="hidden @[600px]:flex flex-col gap-px self-start pr-3 border-r border-line"
          onkeydown={(e) => void onListKey(e)}
        >
          {#each projects as project (project.id)}
            {@const on = project.id === current.id}
            {@const where = projectLocation(project)}
            {@const facts = projectFacts(project)}
            <li
              role="option"
              aria-selected={on}
              tabindex={on ? 0 : -1}
              title={where.full ? `${project.name}\n${where.full}` : project.name}
              class="grid grid-cols-[6px_minmax(0,1fr)_auto] gap-x-2 items-baseline px-2 py-[5px] rounded-[7px] cursor-pointer outline-none transition-colors focus-visible:ring-2 focus-visible:ring-accent/40 {on
                ? 'bg-hover ring-1 ring-inset ring-line'
                : 'hover:bg-hover'}"
              onclick={() => (picked = project.id)}
              onkeydown={(e) => {
                if (e.key === "Enter" || e.key === " ") {
                  e.preventDefault();
                  picked = project.id;
                }
              }}
            >
              <span class="self-center w-1.5 h-1.5 rounded-full {project.is_active ? 'bg-success' : ''}" aria-hidden="true"></span>
              <span class="truncate text-[12.5px] font-medium {on ? 'text-fg' : 'text-fg-2'}">
                {project.name}{#if project.is_active}<span class="sr-only">, open now</span>{/if}
              </span>
              <span class="font-mono text-[10.5px] text-fg-3 text-right">{facts.limit ?? ""}</span>
              <span></span>
              <span class="truncate [direction:rtl] text-left font-mono text-[10.5px] text-muted"><bdi>{where.remoteOnly ? "remote only" : where.short || "no location"}</bdi></span>
              <span class="font-mono text-[10.5px] text-fg-3 text-right">{facts.ignored ?? ""}</span>
            </li>
          {/each}
        </ul>
      {/if}

      <div class="min-w-0">
        {#key current.id}
          <ProjectSettingsCard project={current} onpatch={(changes) => onpatch(current.id, changes)} />
        {/key}
      </div>
    </div>
  </div>
{/if}

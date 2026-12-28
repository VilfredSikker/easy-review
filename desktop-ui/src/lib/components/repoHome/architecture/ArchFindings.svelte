<script lang="ts">
  import type { ArchCompare } from "$lib/protocol/generated/ArchCompare";
  import type { ArchFinding } from "$lib/protocol/generated/ArchFinding";
  import type { ArchMap } from "$lib/protocol/generated/ArchMap";
  import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
  import CompareSummary from "./CompareSummary.svelte";
  import { findingCall } from "./archFocus";
  import type { CallModel } from "./archLayout";
  import { select, selectEdge, type Patch } from "./archState";
  import { BUTTON, FINDING_BORDER, HEADING, LINK, PATHS } from "./archStyle";
  import { FINDING_TONE, findingText, findingTitle, joinNames, labelsOf, mapStatus, pathList, reviewTold } from "./archText";

  interface Props {
    map: ArchMap;
    overlay: ArchOverlay | null;
    compare: ArchCompare | null;
    calls: readonly CallModel[];
    onchange: (patch: Patch) => void;
    onextract: () => void;
    onimport: (json: string) => void;
  }
  const { map, overlay, compare, calls, onchange, onextract, onimport }: Props = $props();

  const told = $derived(overlay ? reviewTold(overlay, map) : null);
  let picker: HTMLInputElement | undefined = $state();

  async function picked(event: Event & { currentTarget: HTMLInputElement }) {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    if (file) onimport(await file.text());
  }

  function target(finding: ArchFinding): Patch | null {
    const call = findingCall(finding, calls);
    if (call) return selectEdge({ from: call.from, to: call.to });
    return finding.parts.length > 0 ? select(finding.parts[0]) : null;
  }
</script>

<div class="flex flex-col gap-4" data-testid="arch-overview">
  <div class="flex flex-col gap-1">
    <h2 class="m-0 text-[16px] font-semibold text-fg">What er Map found</h2>
    <span class="text-[12px] text-fg-3" data-testid="arch-status">{mapStatus(map)}</span>
    <div class="mt-2 flex flex-wrap gap-1.5">
      <input bind:this={picker} class="hidden" type="file" accept=".json,application/json" onchange={picked} data-testid="arch-import-file" />
      <button type="button" class={BUTTON} disabled={map.extracting} onclick={onextract}>{map.commit ? "Extract again" : "Extract"}</button>
      <button type="button" class="{BUTTON} border-transparent bg-transparent text-fg-3" onclick={() => picker?.click()}>Import architecture.json</button>
    </div>
  </div>

  {#if compare}
    <CompareSummary {map} {compare} />
  {/if}

  {#if map.findings.length === 0}
    <p class="m-0 text-[12.5px] text-muted">Nothing to report at this commit.</p>
  {:else}
    <ul class="m-0 flex list-none flex-col gap-2.5 p-0" data-testid="arch-findings">
      {#each map.findings as finding, index (index)}
        {@const jump = target(finding)}
        {@const paths = pathList(finding.paths)}
        <li class="flex flex-col gap-0.5 border-l-2 py-0.5 pl-2.5 text-[12.5px] {FINDING_BORDER[FINDING_TONE[finding.kind]]}">
          <span class="font-semibold {finding.kind === 'port_bypass' ? 'text-error' : 'text-fg'}">{findingTitle(finding.kind, finding.checkFirst)}</span>
          <span class="text-fg-2">{findingText(finding, map)}</span>
          {#if finding.parts.length > 0 && finding.kind !== "port_bypass"}
            <span class="text-[12px] text-fg-3">Parts: {joinNames(labelsOf(finding.parts, map))}</span>
          {/if}
          {#if paths.shown.length > 0}
            <span class="flex flex-col {PATHS}" title={finding.paths.join("\n")} data-testid="arch-finding-paths">
              {#each paths.shown as path (path)}<span class="truncate">{path}</span>{/each}
              {#if paths.more > 0}<span>and {paths.more} more</span>{/if}
            </span>
          {/if}
          {#if jump}
            <button type="button" class={LINK} onclick={() => onchange(jump)} data-testid="arch-finding-show">Show on the map</button>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}

  <div class="-mx-4 h-px bg-line"></div>

  <div class="flex flex-col gap-1">
    <h3 class={HEADING}>What reviews get from it</h3>
    {#if told}
      <p class="m-0 text-[12.5px] text-fg-3" data-testid="arch-review-gets">{told}</p>
    {:else}
      <p class="m-0 text-[12.5px] text-fg-3">A review is told which parts its PR changes and which parts import them.</p>
    {/if}
    <p class="m-0 text-[12.5px] text-fg-3">Each part's paths are the routes its knowledge doc covers, so the doc's freshness follows changes to the part.</p>
  </div>
  <p class="m-0 text-[12.5px] text-muted">Select a part to see its calls, its doc and its findings.</p>
</div>

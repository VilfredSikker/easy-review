<script lang="ts">
  import type { ArchMap } from "$lib/protocol/generated/ArchMap";
  import { findingCall } from "./archFocus";
  import { insideSummary, within, type InsideView } from "./archInside";
  import type { CallModel } from "./archLayout";
  import { selectEdge, type Patch } from "./archState";
  import { BUTTON, FINDING_BORDER, HEADING, LINK, PATHS } from "./archStyle";
  import { findingLook, findingText, pathList } from "./archText";

  interface Props {
    view: InsideView;
    map: ArchMap;
    calls: readonly CallModel[];
    onchange: (patch: Patch) => void;
    onleave: () => void;
  }
  const { view, map, calls, onchange, onleave }: Props = $props();

</script>

<div class="flex flex-col gap-3.5" data-testid="arch-inside-panel">
  <div class="flex flex-col gap-1">
    <h2 class="m-0 text-[16px] font-semibold text-fg">Inside {view.label}</h2>
    <span class="text-[12px] text-fg-3" data-testid="arch-inside-summary">{insideSummary(view)}</span>
    {#if view.folder}<span class="font-mono text-[11.5px] text-fg-3">{view.folder}</span>{/if}
  </div>
  <p class="m-0 text-[12.5px] text-fg-3">
    The parts around it are drawn dashed: above when they call in, below when it calls out. Click one to go back to the whole map with it selected.
  </p>
  {#if view.findings.length > 0}
    <div class="flex flex-col gap-1.5">
      <h3 class={HEADING}>Findings</h3>
      <ul class="m-0 flex list-none flex-col gap-2.5 p-0" data-testid="arch-inside-findings">
        {#each view.findings as finding, index (index)}
          {@const shown = findingLook(finding)}
          {@const call = findingCall(finding, calls)}
          {@const paths = pathList(finding.paths)}
          <li class="flex flex-col gap-0.5 border-l-2 py-0.5 pl-2.5 text-[12.5px] {FINDING_BORDER[shown.tone]}" data-testid="arch-inside-finding" data-kind={finding.kind}>
            <span class="font-semibold {shown.strong}">{shown.title}</span>
            <span class="text-fg-2">{findingText(finding, map, finding.edge ? within(view, finding.edge.from, finding.edge.to) : false)}</span>
            {#if paths.shown.length > 0}
              <span class="flex flex-col {PATHS}" title={finding.paths.join("\n")}>
                {#each paths.shown as path (path)}<span class="truncate">{path}</span>{/each}
                {#if paths.more > 0}<span>and {paths.more} more</span>{/if}
              </span>
            {/if}
            {#if call}
              <button type="button" class={LINK} onclick={() => onchange(selectEdge({ from: call.from, to: call.to }))} data-testid="arch-finding-show"
                >Show on the map</button
              >
            {/if}
          </li>
        {/each}
      </ul>
    </div>
  {/if}
  <div><button type="button" class={BUTTON} onclick={onleave} data-testid="arch-inside-leave">Back to all parts</button></div>
</div>

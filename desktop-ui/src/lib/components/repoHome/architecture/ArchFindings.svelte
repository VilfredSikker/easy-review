<script lang="ts">
  import type { ArchMap } from "$lib/protocol/generated/ArchMap";
  import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
  import { findingTitle, joinNames, labelsOf } from "./archText";

  interface Props {
    map: ArchMap;
    overlay: ArchOverlay | null;
  }
  const { map, overlay }: Props = $props();

  const shown = $derived(overlay?.available && !overlay.extracting && !overlay.error ? overlay : null);
  const touched = $derived(shown ? labelsOf(shown.touched, map) : []);
  const importing = $derived(shown ? labelsOf(shown.importing, map) : []);
</script>

<section class="flex min-w-[260px] flex-1 flex-col gap-3 rounded-lg border border-border bg-surface p-4" aria-labelledby="arch-found">
  <h2 id="arch-found" class="m-0 text-[14px] font-semibold text-fg">What er Map found</h2>
  {#if map.findings.length === 0}
    <p class="m-0 text-[13px] text-muted">Nothing to report at this commit.</p>
  {:else}
    <ul class="m-0 flex list-none flex-col gap-2.5 p-0" data-testid="arch-findings">
      {#each map.findings as finding, index (index)}
        <li class="flex flex-col gap-0.5 text-[13px]">
          <span class="font-medium {finding.kind === 'port_bypass' ? 'text-error' : 'text-fg'}">{findingTitle(finding.kind, finding.checkFirst)}</span>
          <span class="text-fg-2">{finding.summary}</span>
          {#if finding.parts.length > 0}
            <span class="text-[12px] text-fg-3">Parts: {joinNames(labelsOf(finding.parts, map))}</span>
          {/if}
          {#if finding.paths.length > 0}
            <span class="truncate font-mono text-[11px] text-muted" title={finding.paths.join("\n")}>
              {finding.paths.slice(0, 3).join(", ")}{finding.paths.length > 3 ? ` and ${finding.paths.length - 3} more` : ""}
            </span>
          {/if}
        </li>
      {/each}
    </ul>
  {/if}
</section>

<section class="flex min-w-[260px] flex-1 flex-col gap-3 rounded-lg border border-border bg-surface p-4" aria-labelledby="arch-reviews">
  <h2 id="arch-reviews" class="m-0 text-[14px] font-semibold text-fg">What reviews get from it</h2>
  {#if shown && touched.length > 0}
    <p class="m-0 text-[13px] text-fg-2" data-testid="arch-review-gets">
      PR #{shown.pr} changes {joinNames(touched)}. Its review reads their docs{importing.length > 0
        ? ` and is told that ${joinNames(importing)} import them`
        : ""}.
    </p>
  {:else}
    <p class="m-0 text-[13px] text-fg-2">A review is told which parts its PR changes and which parts import them.</p>
  {/if}
  <p class="m-0 text-[13px] text-fg-3">
    Each part's paths are the routes its knowledge doc covers, so the doc's freshness follows changes to the part.
  </p>
</section>

<script lang="ts">
  import Button from "$lib/components/ui/Button.svelte";
  import ArchFindings from "./ArchFindings.svelte";
  import CompareSummary from "./CompareSummary.svelte";
  import MapCanvas from "./MapCanvas.svelte";
  import { layoutMap } from "./archLayout";
  import { compareNote, mapStatus, metaRowCount, overlayNote, runtimeHint } from "./archText";
  import type { ArchView } from "./archView.svelte";

  const { view }: { view: ArchView } = $props();

  const map = $derived(view.map);
  const overlay = $derived(view.overlay);
  const compare = $derived(view.compare);
  const drawn = $derived(overlay?.available && !overlay.extracting && !overlay.error ? overlay : null);
  const overlays = $derived({ overlay: drawn, docs: view.docs, compare });
  const layout = $derived(
    map
      ? layoutMap({
          parts: map.parts,
          edges: map.edges,
          findings: map.findings,
          addedEdges: drawn?.newEdges,
          addedBypasses: drawn?.newBypasses,
          metaRows: metaRowCount(overlays),
        })
      : null,
  );
  const shownCompare = $derived(compare && !compare.extracting && !compare.error ? compare : null);
  const notes = $derived(
    [overlayNote(overlay), view.compareOn && map?.release ? compareNote(compare, map.release, view.compareAsked) : null, view.failure].filter(
      (note): note is string => note !== null,
    ),
  );

  let picker: HTMLInputElement | undefined = $state();

  async function picked(event: Event & { currentTarget: HTMLInputElement }) {
    const file = event.currentTarget.files?.[0];
    event.currentTarget.value = "";
    if (file) await view.importJson(await file.text());
  }

  function choose(event: Event & { currentTarget: HTMLSelectElement }) {
    const value = event.currentTarget.value;
    view.choosePr(value === "" ? null : Number(value));
  }

  const toggleClass = (on: boolean) =>
    `rounded-md border px-3 py-1.5 text-[12px] ${on ? "border-accent-border bg-accent-soft text-fg" : "border-border text-fg-2 hover:bg-hover"}`;
</script>

<div
  class="flex min-h-0 flex-1 flex-col gap-4 overflow-auto p-6"
  role="tabpanel"
  aria-label="Architecture"
  data-testid="repo-home-panel-architecture"
>
  {#if !view.ready}
    <p class="m-0 text-[13px] text-muted">er Map needs a GitHub remote and a local clone of this project.</p>
  {:else if !map}
    <p class="m-0 text-[13px] text-muted">Loading the er Map…</p>
  {:else}
    <div class="flex flex-wrap items-center gap-3">
      <span class="flex-1 text-[13px] text-fg-3" data-testid="arch-status">{mapStatus(map)}</span>
      <input bind:this={picker} class="hidden" type="file" accept=".json,application/json" onchange={picked} data-testid="arch-import-file" />
      <Button onclick={() => picker?.click()}>Import architecture.json</Button>
      <Button variant="primary" disabled={map.extracting} onclick={() => view.extract()}>{map.commit ? "Extract again" : "Extract"}</Button>
    </div>
    {#if runtimeHint(map)}
      <p class="m-0 text-[13px] text-warning" data-testid="arch-runtime">{runtimeHint(map)}</p>
    {/if}
    {#if map.error}
      <p class="m-0 text-[13px] text-error" data-testid="arch-error">{map.error}</p>
    {/if}

    <section class="flex min-h-[max(460px,calc(100%-3rem))] shrink-0 flex-col gap-3 rounded-lg border border-border bg-surface p-4" aria-labelledby="arch-parts">
      <div class="flex flex-wrap items-baseline justify-between gap-2">
        <h2 id="arch-parts" class="m-0 text-[14px] font-semibold text-fg">Parts and how they call each other</h2>
        <div class="flex flex-wrap items-center gap-1.5" role="group" aria-label="Overlays">
          {#if map.prs.length > 0}
            <label class="flex items-center gap-1.5 text-[12px] text-fg-3">
              PR overlay
              <select
                class="rounded-md border border-border bg-bg px-2 py-1 text-[12px] text-fg"
                value={view.pr === null ? "" : String(view.pr)}
                onchange={choose}
                data-testid="arch-pr-overlay"
              >
                <option value="">None</option>
                {#each map.prs as choice (choice.number)}
                  <option value={String(choice.number)} disabled={!choice.available}
                    >#{choice.number} {choice.title}{choice.available ? "" : " (open the PR to fetch it)"}</option
                  >
                {/each}
              </select>
            </label>
          {/if}
          <button type="button" class={toggleClass(view.docs)} aria-pressed={view.docs} onclick={() => view.toggleDocs()}>Doc freshness</button>
          {#if map.release}
            <button type="button" class={toggleClass(view.compareOn)} aria-pressed={view.compareOn} onclick={() => view.toggleCompare()}
              >Main vs {map.release}</button
            >
          {/if}
        </div>
      </div>
      {#each notes as note, index (index)}
        <p class="m-0 text-[12px] text-fg-3" data-testid="arch-note">{note}</p>
      {/each}
      {#if view.canCompare}
        <div><Button onclick={() => view.compareAgain()}>Compare with {map.release}</Button></div>
      {/if}
      {#if layout && layout.bands.length > 0}
        <div class="min-h-[320px] flex-1 overflow-hidden rounded-md border border-border">
          <MapCanvas {layout} {overlays} />
        </div>
        <p class="m-0 text-[12px] text-muted">
          {#if drawn}Orange: parts PR #{drawn.pr} changes. Green: calls it adds.{/if} Red dashed: a call that skips the declared port.
        </p>
      {:else if map.commit}
        <p class="m-0 text-[13px] text-muted">The map has no parts.</p>
      {:else}
        <p class="m-0 text-[13px] text-muted">No map yet. Extract one from this repo, or import an architecture.json.</p>
      {/if}
      {#if shownCompare}
        <CompareSummary {map} compare={shownCompare} />
      {/if}
    </section>

    <div class="flex flex-wrap items-start gap-4">
      <ArchFindings {map} overlay={drawn} />
    </div>
  {/if}
</div>

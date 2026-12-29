<script lang="ts">
  import type { Attachment } from "svelte/attachments";
  import type { ArchFindingKind } from "$lib/protocol/generated/ArchFindingKind";
  import { repoHomeTitle } from "$lib/repoHomeModel";
  import { projectColorVar, projectMonogram, projectTileInk } from "$lib/sidebarModel";
  import { registerRepoEscape } from "$lib/stores/keyboard";
  import { sessionResource } from "$lib/stores/sessionResource.svelte";
  import { themeByName } from "$lib/themes";
  import ArchFindings from "./ArchFindings.svelte";
  import CallPanel from "./CallPanel.svelte";
  import ChangePanel from "./ChangePanel.svelte";
  import ChangeStrip from "./ChangeStrip.svelte";
  import DocsPanel from "./DocsPanel.svelte";
  import InsidePanel from "./InsidePanel.svelte";
  import MapCanvas, { type MapTarget } from "./MapCanvas.svelte";
  import MapEmpty from "./MapEmpty.svelte";
  import PartPanel from "./PartPanel.svelte";
  import { prChange, releaseChange, staleBehind } from "./archChange";
  import { focusOf, type Link } from "./archFocus";
  import { insideState, within } from "./archInside";
  import { layoutMap } from "./archLayout";
  import { lineKey } from "./archRoute";
  import { fileQuery, matches, marked, SEARCH_DEBOUNCE_MS, searchOptions, type OptionGroup } from "./archSearch";
  import { CLEAR, escapePatch, leavePart, openPart, select, selectEdge, toggled, type MapLens, type ArchState, type Patch } from "./archState";
  import { BUTTON, BUTTON_PRIMARY } from "./archStyle";
  import { compareNote, FINDING_CHIP, insideLegend, FINDING_TONE, filesText, legendItems, metaRowCount, nameOf, overlayNote, runtimeHint, staleText, UPWARD } from "./archText";
  import type { ArchView } from "./archView.svelte";

  interface Props {
    view: ArchView;
    state: ArchState;
    onchange: (patch: Patch) => void;
    docHref?: (id: string) => string;
    draftHref?: string;
    project?: { name: string; remote?: string | null } | null;
    onopenpr?: (pr: number, file?: string) => void;
  }
  const { view, state: at, onchange, docHref = () => "#", draftHref = "#", project = null, onopenpr = () => {} }: Props = $props();

  const KINDS: readonly ArchFindingKind[] = ["port_bypass", "layering", "unreferenced_folder", "central_part"];
  const PANEL_RESERVE = 352;
  const CRUMB_RESERVE = 40;
  const DOT = { error: "var(--color-error)", warning: "var(--color-warning)", info: "var(--color-fg-3)" } as const;

  const whole = $derived(view.map);
  const insideNow = $derived(whole && at.open !== null ? insideState(view.inside(at.open), whole) : null);
  const opened = $derived(insideNow?.kind === "drawn" ? insideNow.view : null);
  const map = $derived.by(() => {
    if (!whole || !opened) return whole;
    const own = new Set(opened.parts.map((part) => part.id));
    return { ...whole, parts: [...opened.parts, ...whole.parts.filter((part) => !own.has(part.id))], edges: opened.edges, findings: opened.findings };
  });
  const overlay = $derived(view.overlay);
  const compare = $derived(view.compare);
  const drawn = $derived(overlay?.available && !overlay.extracting && !overlay.error ? overlay : null);
  const shownCompare = $derived(compare && !compare.extracting && !compare.error ? compare : null);
  const change = $derived.by(() => {
    if (!map || at.open !== null) return null;
    if (drawn) return prChange(drawn, map);
    return shownCompare ? releaseChange(shownCompare, map) : null;
  });
  const overlays = $derived({ change, docs: view.docs });
  const layout = $derived.by(() => {
    if (!map) return null;
    if (opened) {
      return layoutMap({ parts: opened.parts, edges: opened.edges, findings: opened.findings, doors: opened.doors, systems: map.systems, layersDeclared: map.layersDeclared });
    }
    return layoutMap({
      parts: change ? [...map.parts, ...change.extraParts] : map.parts,
      edges: map.edges,
      findings: map.findings,
      addedEdges: change?.newCalls,
      addedBypasses: change?.breaks.filter((held) => held.rule === "bypass").map((held) => held.edge),
      goneEdges: change?.goneCalls,
      metaRows: metaRowCount(overlays),
      hide: at.hide,
      layersDeclared: map.layersDeclared,
      systems: map.systems,
    });
  });
  const unfetched = $derived(at.lens === "pr" && at.pr !== null ? (map?.prs.find((choice) => choice.number === at.pr && !choice.available) ?? null) : null);
  const behind = $derived(map && at.lens === "pr" ? staleBehind(drawn, map) : null);
  let dismissed = $state<string | null>(null);
  const staleKey = $derived(drawn ? `${drawn.pr}|${drawn.mergeBase ?? ""}` : null);
  const staleShown = $derived(behind !== null && staleKey !== dismissed);
  const bypassed = $derived(new Map<string, Link>((layout?.calls ?? []).filter((call) => call.bypass).map((call) => [call.key, call])));
  const upward = $derived(new Map<string, Link>((layout?.calls ?? []).filter((call) => call.upward !== null).map((call) => [call.key, call])));
  const upwardKind = $derived(layout?.calls.find((call) => call.upward !== null)?.upward ?? null);
  const tiles = $derived(layout ? layout.bands.flatMap((band) => band.tiles) : []);
  const pathsOf = $derived(new Map((map?.parts ?? []).map((part) => [part.id, part.paths])));
  const searchable = $derived([
    ...tiles.map((tile) => ({ id: tile.id, label: tile.label, paths: pathsOf.get(tile.id) ?? [] })),
    ...(map?.parts ?? []).filter((part) => !tiles.some((tile) => tile.id === part.id)),
  ]);
  const hits = $derived(new Set(at.q.trim() === "" ? [] : searchable.filter((item) => tiles.some((tile) => tile.id === item.id) && matches(item, at.q)).map((item) => item.id)));
  const selectedCall = $derived.by(() => {
    const edge = at.edge;
    if (!edge || !layout) return null;
    return layout.calls.find((call) => call.key === lineKey(edge.from, edge.to)) ?? null;
  });
  const selectedPart = $derived.by(() => {
    const id = at.part;
    if (id === null || !map) return null;
    const known =
      map.parts.some((part) => part.id === id) ||
      (change?.extraParts.some((part) => part.id === id) ?? false) ||
      (layout?.calls.some((call) => call.to === id || call.from === id) ?? false);
    return known ? id : null;
  });
  const focus = $derived(
    map && layout ? focusOf({ ...at, part: selectedPart, edge: selectedCall ? at.edge : null }, layout.calls, map.findings, bypassed, upward) : null,
  );
  const chips = $derived(
    map
      ? KINDS.map((kind) => {
          const count = kind === "layering" ? upward.size : map.findings.filter((finding) => finding.kind === kind && finding.parts.length > 0).length;
          const up = kind === "layering" && upwardKind ? UPWARD[upwardKind] : null;
          return { kind, count, text: up ? up.chip : FINDING_CHIP[kind], dot: up ? up.color : DOT[FINDING_TONE[kind]] };
        }).filter((chip) => chip.count > 0)
      : [],
  );
  const lenses = $derived.by(() => {
    if (!map) return [];
    const out: { lens: MapLens; label: string }[] = [{ lens: "map", label: "Map" }];
    if (map.prs.length > 0) out.push({ lens: "pr", label: "Compare to a PR" });
    if (map.release) out.push({ lens: "release", label: `Since ${map.release}` });
    out.push({ lens: "docs", label: "Doc freshness" });
    return out;
  });
  const lens = $derived(lenses.some((item) => item.lens === at.lens) ? at.lens : "map");
  const legend = $derived(opened ? insideLegend(layout?.calls) : legendItems(lens, upwardKind));
  const chosenPr = $derived(at.pr !== null && map?.prs.some((choice) => choice.number === at.pr) ? String(at.pr) : "");
  const notes = $derived(
    [
      overlayNote(overlay),
      lens === "pr" && view.pr === null && unfetched === null && map && map.prs.length > 0 ? "Choose a PR whose head is in this clone." : null,
      view.compareOn && map?.release ? compareNote(compare, map.release, view.compareAsked) : null,
      view.failure,
    ].filter((note): note is string => note !== null),
  );

  const runtimeShown = $derived(map !== null && map.commit !== null && runtimeHint(map) !== null);
  const errorShown = $derived(map?.error && !(map.commit === null && map.runtime === "missing") ? map.error : null);

  let search: HTMLInputElement | undefined = $state();
  let canvas: ReturnType<typeof MapCanvas> | undefined = $state();
  let draft = $state<string | null>(null);
  let searching = $state(false);
  let active = $state(0);
  let asked = $state<string | null>(null);
  let pending: ReturnType<typeof setTimeout> | undefined;
  const query = $derived(draft ?? at.q);
  const fileHits = $derived(view.files(asked));
  const found = $derived(searchOptions(searchable, fileHits?.files ?? [], query));
  const groups = $derived(
    (["parts", "paths", "files"] as const)
      .map((group) => ({ group, options: found.map((option, index) => ({ option, index })).filter(({ option }) => option.group === group) }))
      .filter((held) => held.options.length > 0),
  );
  const listed = $derived(searching && query.trim() !== "");
  const GROUP_TITLE: Readonly<Record<OptionGroup, string>> = { parts: "Parts", paths: "Paths a part covers", files: "Files" };

  const theme = $derived(themeByName(sessionResource.theme));
  const mapless = $derived(map !== null && !map.commit && unfetched === null && !(layout && layout.layers.length > 0));
  const panelShown = $derived(!mapless && (!at.full || selectedCall !== null || selectedPart !== null));

  function choose(next: MapLens) {
    if (next === lens) return;
    onchange({ ...CLEAR, open: null, lens: next, pr: next === "pr" ? (at.pr ?? view.firstPr()) : null });
    if (next === "release") void view.askCompare();
  }

  function choosePr(event: Event & { currentTarget: HTMLSelectElement }) {
    const value = event.currentTarget.value;
    onchange({ ...CLEAR, pr: value === "" ? null : Number(value) });
  }

  const goto = (id: string): Patch => (opened?.doors.has(id) ? leavePart(id) : select(id));

  function selected(target: MapTarget) {
    if (target === null) onchange(CLEAR);
    else if ("part" in target) onchange(goto(target.part));
    else onchange(selectEdge(target.edge));
  }

  function typed(event: Event & { currentTarget: HTMLInputElement }) {
    draft = event.currentTarget.value;
    active = 0;
    onchange({ q: draft });
    clearTimeout(pending);
    const next = fileQuery(draft);
    pending = setTimeout(() => (asked = next), SEARCH_DEBOUNCE_MS);
  }

  function focused() {
    searching = true;
    if (draft === null) asked = fileQuery(at.q);
  }

  const settles: Attachment = () => () => clearTimeout(pending);

  function picked(id: string) {
    clearTimeout(pending);
    asked = null;
    draft = null;
    searching = false;
    search?.blur();
    const layer = map?.parts.find((part) => part.id === id)?.layer;
    const own = opened?.parts.some((part) => part.id === id && !opened.doors.has(id)) ?? false;
    onchange({ ...select(id), open: own ? at.open : null, q: "", ...(layer !== undefined && at.hide.includes(layer) ? { hide: at.hide.filter((held) => held !== layer) } : {}) });
  }

  function searchKey(event: KeyboardEvent) {
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      if (found.length > 0) active = (active + (event.key === "ArrowDown" ? 1 : found.length - 1)) % found.length;
    } else if (event.key === "Enter" && found[active]) {
      event.preventDefault();
      picked(found[active].id);
    } else if (event.key === "Escape") {
      event.preventDefault();
      clearTimeout(pending);
      asked = null;
      draft = null;
      searching = false;
      search?.blur();
      if (at.q !== "") onchange({ q: "" });
    }
  }

  function typing(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    return ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName) || target.isContentEditable;
  }

  function keyed(event: KeyboardEvent) {
    if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey || typing(event.target)) return;
    if (event.key !== "/" && event.key !== "f" && event.key !== "F") return;
    if (document.querySelector("[data-modal]")) return;
    event.preventDefault();
    if (event.key === "/") search?.focus();
    else onchange({ full: !at.full });
  }

  const escapes: Attachment = () => {
    registerRepoEscape(() => {
      const patch = escapePatch(at);
      if (patch === null) return false;
      onchange(patch);
      return true;
    });
    return () => registerRepoEscape(null);
  };

  const lensClass = (on: boolean) =>
    `rounded-[5px] px-2.5 py-[3px] text-[12.5px] font-medium whitespace-nowrap ${on ? "bg-surface text-fg shadow-[0_0_0_1px_var(--color-border)]" : "text-fg-3 hover:text-fg-2"}`;
  const chipClass = "inline-flex items-center gap-1.5 rounded-full border px-2 py-px text-[12px] whitespace-nowrap";
  const hitPlace = (group: OptionGroup, id: string) => {
    if (!map) return "";
    if (group === "paths") return nameOf(id, map);
    if (group === "files") return `in ${nameOf(id, map)}`;
    const part = map.parts.find((held) => held.id === id);
    if (!part) return "Outside system";
    const layer = part.layer || "Unlayered";
    return at.hide.includes(part.layer) ? `${layer}, hidden` : `${layer}, ${filesText(part.files)}`;
  };
</script>

<svelte:window onkeydown={keyed} />

<div class="flex min-h-0 flex-1 flex-col" role="tabpanel" aria-label="Architecture" data-testid="repo-home-panel-architecture" {@attach escapes} {@attach settles}>
  {#if !view.ready}
    <p class="m-0 p-6 text-[13px] text-muted">er Map needs a GitHub remote and a local clone of this project.</p>
  {:else if !map}
    <p class="m-0 p-6 text-[13px] text-muted">Loading the er Map…</p>
  {:else}
    <div class="flex min-h-11 flex-wrap items-center gap-2 border-b border-line px-3.5 py-1.5" data-testid="arch-toolbar">
      {#if at.full && project}
        <span class="mr-1 flex items-center gap-2 text-[13px] font-semibold text-fg" data-testid="arch-full-title">
          <span
            class="grid h-[18px] w-[18px] shrink-0 place-items-center rounded-[5px] text-[10px] font-bold"
            style="background:{projectColorVar(project.name)};color:{projectTileInk(theme, project.name)}"
            aria-hidden="true">{projectMonogram(project.name)}</span
          >
          {repoHomeTitle(project)}
        </span>
      {/if}
      <div class="flex shrink-0 gap-0.5 rounded-[7px] bg-card p-0.5" role="group" aria-label="Map lens" data-testid="arch-lenses">
        {#each lenses as item (item.lens)}
          <button type="button" class={lensClass(lens === item.lens)} aria-pressed={lens === item.lens} onclick={() => choose(item.lens)}
            >{item.label}</button
          >
        {/each}
      </div>
      {#if lens === "pr"}
        <select
          class="w-36 max-w-72 grow rounded-md border border-border bg-bg px-2 py-[3px] text-[12.5px] text-fg"
          value={chosenPr}
          onchange={choosePr}
          aria-label="PR"
          data-testid="arch-pr-overlay"
        >
          <option value="">Choose a PR</option>
          {#each map.prs as choice (choice.number)}
            <option value={String(choice.number)} disabled={!choice.available}
              >#{choice.number} {choice.title}{choice.available ? "" : ", open the PR to fetch it"}</option
            >
          {/each}
        </select>
      {/if}
      <div class="relative w-36 max-w-52 grow">
        <svg class="pointer-events-none absolute top-[7px] left-2" width="12" height="12" viewBox="0 0 12 12" aria-hidden="true">
          <circle cx="5" cy="5" r="3.8" stroke="var(--color-muted)" stroke-width="1.4" fill="none" />
          <path d="M8 8l3 3" stroke="var(--color-muted)" stroke-width="1.4" />
        </svg>
        <input
          bind:this={search}
          class="w-full rounded-md border border-border bg-bg py-1 pr-7 pl-6 text-[12.5px] text-fg outline-none focus:border-accent-border"
          placeholder="Find a part or path"
          autocomplete="off"
          aria-label="Find a part or path"
          value={query}
          oninput={typed}
          onfocus={focused}
          onblur={() => {
            searching = false;
            draft = null;
          }}
          onkeydown={searchKey}
          data-testid="arch-search"
        />
        <kbd class="pointer-events-none absolute top-[5px] right-[7px] rounded border border-border bg-surface px-1 font-mono text-[10.5px] text-muted">/</kbd>
        {#if listed}
          <div class="absolute top-[30px] left-0 z-30 w-[470px] rounded-lg border border-border bg-card p-1 text-[12.5px] shadow-xl" role="listbox" data-testid="arch-search-list">
            {#if found.length === 0}
              <div class="px-2 pt-1.5 pb-0.5 text-[11.5px] text-muted">No part or path matches.</div>
            {:else}
              {#each groups as held (held.group)}
                <div class="px-2 pt-1.5 pb-0.5 text-[11.5px] text-muted" data-testid="arch-search-group">{GROUP_TITLE[held.group]}</div>
                {#each held.options as { option, index } (option.key)}
                  {@const mark = marked(option.text, query)}
                  <button
                    type="button"
                    role="option"
                    aria-selected={index === active}
                    class="flex w-full items-baseline gap-2 rounded-[5px] px-2 py-1 text-left {index === active ? 'bg-hover' : ''}"
                    onmousedown={(event) => {
                      event.preventDefault();
                      picked(option.id);
                    }}
                    data-testid="arch-search-hit"
                    data-group={option.group}
                  >
                    <span class="min-w-0 truncate {option.group === 'parts' ? '' : 'font-mono text-[11.5px] text-fg-2'}"
                      >{mark.before}<span class="text-accent">{mark.match}</span>{mark.after}</span
                    >
                    <span class="ml-auto shrink-0 text-[11.5px] text-muted">{hitPlace(option.group, option.id)}</span>
                  </button>
                {/each}
              {/each}
            {/if}
          </div>
        {/if}
      </div>
      <div class="ml-auto flex shrink-0 items-center gap-2" data-testid="arch-toolbar-end">
        {#if canvas}
          <div class="flex shrink-0 items-center overflow-hidden rounded-md border border-border text-[12.5px] text-fg-2" role="group" aria-label="Zoom" data-testid="arch-zoom-controls">
            <button type="button" class="border-r border-border bg-surface px-[9px] py-1 hover:bg-hover" title="Zoom out (-)" aria-label="Zoom out" onclick={() => canvas?.zoom(-1)}>−</button>
            <span class="flex min-w-12 items-center justify-center self-stretch border-r border-border px-2 font-mono text-[11.5px] text-fg-3" data-testid="arch-zoom">{canvas.percent()}</span>
            <button type="button" class="border-r border-border bg-surface px-[9px] py-1 hover:bg-hover" title="Zoom in (+)" aria-label="Zoom in" onclick={() => canvas?.zoom(1)}>+</button>
            <button type="button" class="bg-surface px-[9px] py-1 hover:bg-hover" title="Fit to screen (0)" onclick={() => canvas?.fit()} data-testid="arch-fit">Fit</button>
          </div>
        {/if}
        {#if at.full}
          <button type="button" class={BUTTON} title="Exit full screen (Esc)" onclick={() => onchange({ full: false })} data-testid="arch-full-exit"
            >Exit full screen <kbd class="ml-1 rounded border border-border bg-surface px-1 font-mono text-[10.5px] text-muted">Esc</kbd></button
          >
        {:else}
          <button type="button" class={BUTTON} title="Full screen (F)" onclick={() => onchange({ full: true })} data-testid="arch-full-enter">⤢ Full screen</button>
        {/if}
      </div>
    </div>

    {#if layout && layout.layers.length > 0 && at.open === null}
      <div class="flex items-center gap-3 border-b border-line px-3.5 py-1.5 text-[12px] text-muted" data-testid="arch-chips">
        <div class="flex max-w-[calc(100%-4.5rem)] shrink-0 flex-wrap items-center gap-1">
          <span>Layers</span>
          {#each layout.layers as layer (layer)}
            {@const shown = !at.hide.includes(layer)}
            <button
              type="button"
              class="{chipClass} {shown ? 'border-border text-fg-3' : 'border-dashed border-border text-muted line-through'}"
              aria-pressed={shown}
              onclick={() => onchange({ hide: toggled(at.hide, layer) })}
              data-testid="arch-layer-chip">{layer}</button
            >
          {/each}
          {#if chips.length > 0}
            <span class="ml-2">Findings</span>
            {#each chips as chip (chip.kind)}
              {@const on = at.only.includes(chip.kind)}
              <button
                type="button"
                class="{chipClass} {on ? 'border-accent-border bg-accent-soft text-fg' : 'border-border text-fg-3'}"
                aria-pressed={on}
                onclick={() => onchange({ ...CLEAR, only: toggled(at.only, chip.kind) })}
                data-testid="arch-finding-chip"
              >
                <span class="h-[7px] w-[7px] rounded-full" style:background={chip.dot}></span>
                {chip.text}
                <span class="font-mono text-[11px] text-muted">{chip.count}</span>
              </button>
            {/each}
          {/if}
        </div>
        {#if map.commit}
          <span
            class="ml-auto flex h-[18px] min-w-0 flex-row-reverse flex-wrap items-center gap-x-1 overflow-hidden whitespace-nowrap text-fg-3"
            title="Map at {map.commit.slice(0, 7)}"
            data-testid="arch-map-stamp"
          >
            <span class="sr-only">Map at {map.commit.slice(0, 7)}</span>
            <span class="font-mono leading-[18px]" aria-hidden="true">{map.commit.slice(0, 7)}</span>
            <span class="leading-[18px]" aria-hidden="true" data-testid="arch-map-stamp-label">Map at</span>
          </span>
        {/if}
      </div>
    {/if}

    {#if runtimeShown || errorShown || notes.length > 0 || view.canCompare}
      <div class="flex flex-col gap-1 border-b border-line bg-surface px-3.5 py-2 text-[12.5px]">
        {#if runtimeShown}
          <p class="m-0 text-warning" data-testid="arch-runtime">{runtimeHint(map)}</p>
        {/if}
        {#if errorShown}
          <p class="m-0 text-error" data-testid="arch-error">{errorShown}</p>
        {/if}
        {#each notes as note, index (index)}
          <p class="m-0 text-fg-3" data-testid="arch-note">{note}</p>
        {/each}
        {#if view.canCompare && map.release}
          <div><button type="button" class={BUTTON} onclick={() => view.compareAgain()}>Compare with {map.release}</button></div>
        {/if}
      </div>
    {/if}

    {#if change && !unfetched}
      <ChangeStrip {map} {change} state={at} {onchange} />
    {/if}

    <div class="relative flex min-h-0 flex-1">
      <div class="flex min-w-0 flex-1 flex-col">
        <div class="relative min-h-[320px] min-w-0 flex-1">
          {#if unfetched}
            <div class="mx-auto flex max-w-[330px] flex-col items-center gap-2.5 p-5 pt-16 text-center" data-testid="arch-unfetched">
              <h3 class="m-0 text-[14px] font-semibold text-fg">PR #{unfetched.number}'s head is not in this clone</h3>
              <p class="m-0 text-[12.5px] text-fg-3">Repo Home does not fetch. Open the PR once and its head comes down with it; the map then reads it.</p>
              <button type="button" class={BUTTON_PRIMARY} onclick={() => onopenpr(unfetched.number)}>Open PR #{unfetched.number}</button>
            </div>
          {:else if insideNow && insideNow.kind !== "drawn"}
            <div class="mx-auto flex max-w-[360px] flex-col items-center gap-2.5 p-5 pt-16 text-center" data-testid="arch-inside-state" data-state={insideNow.kind}>
              <p class="m-0 text-[12.5px] text-fg-3">
                {#if insideNow.kind === "loading"}Reading inside {nameOf(at.open ?? "", map)}…{:else if insideNow.kind === "failed"}{insideNow.text}{:else}{nameOf(
                    at.open ?? "",
                    map,
                  )} has no folders or files to draw.{/if}
              </p>
              <button type="button" class={BUTTON} onclick={() => onchange(leavePart(at.open))}>Back to all parts</button>
            </div>
          {:else if layout && layout.bands.length > 0}
            <MapCanvas
              bind:this={canvas}
              {layout}
              {overlays}
              fitOn={{ lens, open: at.open, hide: at.hide, full: at.full }}
              reserveRight={at.full && panelShown ? PANEL_RESERVE : 0}
              reserveTop={opened ? CRUMB_RESERVE : 0}
              {focus}
              part={selectedPart}
              edge={selectedCall ? at.edge : null}
              {hits}
              onselect={selected}
              onopen={(id) => onchange(openPart(id))}
            />
            {#if opened}
              <div
                class="absolute top-2.5 left-3 z-10 flex items-center gap-1.5 rounded-[7px] border border-border bg-surface/95 px-2.5 py-[3px] text-[12.5px] text-fg-3"
                data-testid="arch-crumbs"
                data-map-control
              >
                <button type="button" class="hover:text-fg" onclick={() => onchange(leavePart())}>All parts</button>
                <span aria-hidden="true">›</span>
                <span class="font-semibold text-fg">{opened.label}</span>
              </div>
            {/if}
            {#if lens === "pr" && overlay?.extracting}
              <div
                class="pointer-events-none absolute top-1/2 left-1/2 z-10 -translate-x-1/2 -translate-y-1/2 rounded-md bg-bg/85 px-3 py-1.5 text-[12.5px] text-fg-3"
                data-testid="arch-reading"
              >
                The map stays as it is until the PR is read.
              </div>
            {/if}
            {#if staleShown && drawn && behind !== null && map.commit && drawn.mergeBase}
              <div
                class="absolute top-2.5 right-3 left-3 z-10 flex flex-col items-start gap-1.5 rounded-lg border border-warning/35 bg-[color-mix(in_srgb,var(--color-warning)_12%,var(--color-bg))] px-3 py-[7px] text-[12.5px] text-warning"
                style:right="{(at.full && panelShown ? PANEL_RESERVE : 0) + 12}px"
                data-testid="arch-stale"
              >
                <span><span class="font-semibold">The map is older than this PR's base.</span> {staleText(drawn.pr, map.commit, drawn.mergeBase, behind)}</span>
                <span class="flex flex-wrap gap-1.5">
                  <button type="button" class={BUTTON_PRIMARY} disabled={map.extracting} onclick={() => view.extract()}>Extract again</button>
                  <button type="button" class={BUTTON} onclick={() => (dismissed = staleKey)}>Show it anyway</button>
                </span>
              </div>
            {/if}
          {:else if layout && layout.layers.length > 0}
            <p class="m-0 p-6 text-[13px] text-muted">Every layer is hidden. Turn one back on above.</p>
          {:else if map.commit}
            <p class="m-0 p-6 text-[13px] text-muted">The map has no parts.</p>
          {:else}
            <MapEmpty
              repo={map.repo}
              runtimeMissing={map.runtime === "missing"}
              extracting={map.extracting}
              onextract={() => view.extract()}
              onimport={(json) => view.importJson(json)}
            />
          {/if}
        </div>
        <div class="flex flex-none flex-wrap items-center gap-x-4 gap-y-1 border-t border-line bg-bg px-3.5 py-1.5 text-[11.5px] text-fg-3" data-testid="arch-legend">
          {#each legend as item (item.text)}
            <span class="flex items-center gap-1.5 whitespace-nowrap">
              {#if item.mark === "box"}
                <span class="inline-block h-[9px] w-3 rounded-[3px] border-[1.5px]" style:border-color={item.color}></span>
              {:else}
                <span class="inline-block w-5 border-t-2 {item.mark === 'dash' ? 'border-dashed' : ''}" style:border-color={item.color}></span>
              {/if}
              {item.text}
            </span>
          {/each}
          {#if legend.length <= 3}
            <span class="ml-auto truncate text-muted" title="Drag to pan, scroll to zoom, 0 fit, / find, F full screen"
              >Drag to pan, scroll to zoom, <kbd>0</kbd> fit, <kbd>/</kbd> find, <kbd>F</kbd> full screen</span
            >
          {/if}
        </div>
      </div>

      <aside
        class="flex w-[340px] flex-none flex-col gap-3.5 overflow-auto bg-surface px-4 py-3.5 {at.full
          ? 'absolute top-3 right-3 bottom-10 z-20 rounded-[10px] border border-border shadow-[0_12px_40px_rgb(0_0_0/0.65)]'
          : 'border-l border-line'}"
        class:hidden={!panelShown}
        aria-label="Details"
        data-testid="arch-panel"
        data-floating={at.full}
      >
        {#if selectedCall}
          <CallPanel
            call={selectedCall}
            {map}
            {change}
            {onchange}
            {onopenpr}
            onmark={change === null ? (from, to) => view.markOnPurpose(from, to) : null}
            marked={view.marked === `${selectedCall.from}>${selectedCall.to}`}
            {goto}
            within={within(opened, selectedCall.from, selectedCall.to)}
          />
        {:else if selectedPart !== null && layout}
          <PartPanel
            id={selectedPart}
            {map}
            calls={layout.calls}
            {change}
            trace={at.trace}
            {docHref}
            {draftHref}
            {onchange}
            {onopenpr}
            onopen={opened ? null : (id) => onchange(openPart(id))}
            inside={opened !== null}
            within={(from, to) => within(opened, from, to)}
          />
        {:else if opened}
          <InsidePanel view={opened} {map} calls={layout?.calls ?? []} {onchange} onleave={() => onchange(leavePart())} />
        {:else if change}
          <ChangePanel {map} {change} overlay={drawn} {onchange} {onopenpr} />
        {:else if lens === "docs"}
          <DocsPanel {map} onrefresh={(ids) => view.refreshDocs(ids)} />
        {:else}
          <ArchFindings
            {map}
            calls={layout?.calls ?? []}
            {onchange}
            onextract={() => view.extract()}
            onimport={(json) => view.importJson(json)}
          />
        {/if}
      </aside>
    </div>
  {/if}
</div>

<script lang="ts">
  import type { Attachment } from "svelte/attachments";
  import type { PillTone } from "$lib/pillTone";
  import type { Focus } from "./archFocus";
  import { META_LINE, type LineModel, type MapLayout, type TileModel } from "./archLayout";
  import { lineKey } from "./archRoute";
  import type { EdgeRef } from "./archState";
  import { clipText, FRESHNESS_BAR, tileMeta, tileTone, UPWARD, type Overlays } from "./archText";
  import {
    bringIntoView,
    cameraTransform,
    centreAt,
    fitCamera,
    MIN_ZOOM,
    MINI,
    minimap,
    minimapToWorld,
    panBy,
    wheelFactor,
    zoomAt,
    zoomPercent,
    zoomStep,
    type Camera,
  } from "./mapCamera";

  export type MapTarget = { part: string } | { edge: EdgeRef } | null;

  interface Props {
    layout: MapLayout;
    overlays: Overlays;
    resetKey?: string;
    reserveRight?: number;
    focus?: Focus | null;
    part?: string | null;
    edge?: EdgeRef | null;
    hits?: ReadonlySet<string>;
    onselect?: (target: MapTarget) => void;
    onopen?: (part: string) => void;
  }
  const {
    layout,
    overlays,
    resetKey = "",
    reserveRight = 0,
    focus = null,
    part = null,
    edge = null,
    hits = new Set(),
    onselect = () => {},
    onopen = () => {},
  }: Props = $props();

  const uid = $props.id();
  const DRAG_SLOP = 3;
  const TONE_FILL: Readonly<Record<PillTone, string>> = {
    neutral: "var(--color-muted)",
    info: "var(--color-info)",
    success: "var(--color-success)",
    warning: "var(--color-warning)",
    "risk-high": "var(--color-risk-high)",
    "risk-med": "var(--color-risk-med)",
    "risk-low": "var(--color-risk-low)",
  };

  let width = $state(0);
  let height = $state(0);
  let moved = $state<{ key: string; camera: Camera } | null>(null);
  let drag = $state<{ x: number; y: number; camera: Camera; panning: boolean } | null>(null);
  let shownTarget = $state<string | null>(null);
  let panned = false;
  let fits = $state(0);
  let heldReserve: { key: string; fits: number; reserve: number } | null = null;

  const view = $derived({ width, height });
  const visible = $derived({ width: Math.max(0, width - reserveRight), height });
  const fitKey = $derived(`${resetKey}|${layout.bounds.x},${layout.bounds.y},${layout.bounds.width},${layout.bounds.height}`);
  // ADR 0211
  const fitReserve = $derived.by(() => {
    const key = fitKey;
    const at = fits;
    if (heldReserve === null || heldReserve.key !== key || heldReserve.fits !== at) heldReserve = { key, fits: at, reserve: reserveRight };
    return heldReserve.reserve;
  });
  const fitted = $derived(fitCamera(layout.bounds, view, fitReserve));
  const floor = $derived(Math.min(MIN_ZOOM, fitted.k));
  const tiles = $derived(layout.bands.flatMap((band) => band.tiles));
  const targetId = $derived(part ?? edge?.from ?? null);
  const aimed = $derived(targetId === null ? undefined : tiles.find((tile) => tile.id === targetId));
  const targetKey = $derived(aimed ? `${fitKey}|${aimed.id}` : null);
  const base = $derived(moved !== null && moved.key === fitKey ? moved.camera : fitted);
  const camera = $derived(aimed && targetKey !== shownTarget ? bringIntoView(base, { x: aimed.x, y: aimed.y, width: aimed.w, height: aimed.h }, visible) : base);
  const mini = $derived(minimap(layout.bounds, camera, visible));
  const edgeId = $derived(edge ? lineKey(edge.from, edge.to) : null);

  function move(next: Camera) {
    moved = { key: fitKey, camera: next };
    shownTarget = targetKey;
  }

  function fit() {
    moved = null;
    fits += 1;
    shownTarget = targetKey;
  }

  function clicked(event: MouseEvent) {
    if (panned) {
      panned = false;
      return;
    }
    if (!(event.target instanceof Element) || event.target.closest("[data-map-control]")) return;
    const tile = event.target.closest<SVGGElement>("[data-part]");
    const call = event.target.closest<SVGGElement>("[data-call-from]");
    if (tile?.dataset.part !== undefined) onselect(tile.dataset.part === part ? null : { part: tile.dataset.part });
    else if (call?.dataset.callFrom !== undefined && call.dataset.callTo !== undefined) onselect({ edge: { from: call.dataset.callFrom, to: call.dataset.callTo } });
    else if (part !== null || edge !== null) onselect(null);
  }

  function opened(event: MouseEvent) {
    if (!(event.target instanceof Element)) return;
    const id = event.target.closest<SVGGElement>("[data-part]")?.dataset.part;
    const tile = id === undefined ? undefined : tiles.find((held) => held.id === id);
    if (tile && !tile.outside && !tile.door) onopen(tile.id);
  }

  function entered(event: KeyboardEvent, chosen: MapTarget) {
    if (event.key !== "Enter" && event.key !== " ") return;
    event.preventDefault();
    onselect(chosen);
  }

  const tileKind = (tile: TileModel, tone: string) => {
    if (tile.outside) return "outside";
    return tile.door ? "door" : tone;
  };
  const tileClass = (tile: TileModel, tone: string) =>
    [
      "tile",
      tileKind(tile, tone),
      tile.id === part ? "sel" : "",
      focus && !focus.parts.has(tile.id) ? "dim" : "",
      part === null && edge === null && hits.has(tile.id) ? "hit" : "",
    ].join(" ");

  const callClass = (line: LineModel) => {
    const unchanged = overlays.change && !line.added && !line.gone && !line.bypass && line.upward === null ? " base" : "";
    if (line.key === edgeId) return "call sel";
    if (!focus) return `call${unchanged}`;
    return focus.edges.has(line.key) ? "call hot" : "call dim";
  };
  const wheel: Attachment<HTMLDivElement> = (el) => {
    const onWheel = (event: WheelEvent) => {
      event.preventDefault();
      const box = el.getBoundingClientRect();
      move(zoomAt(camera, { x: event.clientX - box.left, y: event.clientY - box.top }, wheelFactor(event.deltaY, event.deltaMode), floor));
    };
    el.addEventListener("wheel", onWheel, { passive: false });
    return () => el.removeEventListener("wheel", onWheel);
  };

  function pressed(event: PointerEvent & { currentTarget: HTMLDivElement }) {
    if (event.button !== 0 || (event.target instanceof Element && event.target.closest("[data-map-control]"))) return;
    panned = false;
    drag = { x: event.clientX, y: event.clientY, camera, panning: false };
  }

  function dragged(event: PointerEvent & { currentTarget: HTMLDivElement }) {
    if (!drag) return;
    const dx = event.clientX - drag.x;
    const dy = event.clientY - drag.y;
    if (!drag.panning && Math.abs(dx) + Math.abs(dy) <= DRAG_SLOP) return;
    if (!drag.panning) event.currentTarget.setPointerCapture?.(event.pointerId);
    drag.panning = true;
    move(panBy(drag.camera, dx, dy));
  }

  function released() {
    panned = drag?.panning ?? false;
    drag = null;
  }

  function typing(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false;
    return ["INPUT", "TEXTAREA", "SELECT"].includes(target.tagName) || target.isContentEditable;
  }

  function keyed(event: KeyboardEvent) {
    if (event.defaultPrevented || event.ctrlKey || event.metaKey || event.altKey || typing(event.target)) return;
    if (document.querySelector("[data-modal]")) return;
    if (event.key === "0") fit();
    else if (event.key === "+" || event.key === "=") move(zoomStep(camera, visible, 1, floor));
    else if (event.key === "-") move(zoomStep(camera, visible, -1, floor));
    else return;
    event.preventDefault();
  }

  function jumped(event: MouseEvent & { currentTarget: SVGSVGElement }) {
    const box = event.currentTarget.getBoundingClientRect();
    move(centreAt(camera, minimapToWorld(mini, { x: event.clientX - box.left, y: event.clientY - box.top }), visible));
  }

  const lineStroke = (line: LineModel) => {
    if (line.gone) return "gone";
    if (line.bypass) return "bad";
    if (line.upward === "breaks") return "up";
    if (line.upward === "points") return "warn";
    return line.added ? "add" : "plain";
  };

  const marker = (line: LineModel, stroke: string) => {
    if (line.key === edgeId) return "sel";
    if (stroke === "plain" && focus?.edges.has(line.key)) return "hot";
    return stroke === "up" ? "bad" : stroke;
  };

  const tileName = (tile: TileModel) => (tile.label === tile.id ? tile.id : `${tile.label} (${tile.id})`);

  const labelMax = (tile: TileModel) => (tile.w > 150 ? 20 : 17);
  const metaMax = (tile: TileModel) => Math.floor((tile.w - 12) / 5.8);
  const labelY = (tile: TileModel) => (tile.h - (layout.metaRows - 1) * META_LINE) / 2 - 3;
  const bandCount = (count: number, outside: boolean) => {
    if (outside) return count === 1 ? "1 system" : `${count} systems`;
    return count === 1 ? "1 part" : `${count} parts`;
  };
</script>

<svelte:window onkeydown={keyed} />

<!-- svelte-ignore a11y_no_static_element_interactions, a11y_click_events_have_key_events (pointer pan and wheel zoom surface; the zoom buttons and the 0, + and - keys do the same, and each tile and call takes Enter) -->
<div
  class="arch-canvas relative h-full w-full touch-none select-none overflow-hidden {drag?.panning ? 'cursor-grabbing' : 'cursor-grab'}"
  bind:clientWidth={width}
  bind:clientHeight={height}
  {@attach wheel}
  onpointerdown={pressed}
  onpointermove={dragged}
  onpointerup={released}
  onpointercancel={released}
  onclick={clicked}
  ondblclick={opened}
  data-testid="arch-graph"
>
  <svg class="absolute inset-0 h-full w-full {layout.big ? 'big' : ''}" role="img" aria-label="How the parts call each other" data-testid="arch-svg">
    <defs>
      {#each [["plain", "var(--color-muted)"], ["bad", "var(--color-error)"], ["warn", "var(--color-warning)"], ["add", "var(--color-success)"], ["gone", "var(--color-muted)"], ["hot", "var(--color-fg-3)"], ["sel", "var(--color-fg)"]] as [name, fill] (name)}
        <marker id="{uid}-{name}" viewBox="0 0 8 8" refX="7" refY="4" markerUnits="userSpaceOnUse" markerWidth="9" markerHeight="9" orient="auto-start-reverse">
          <path d="M0 0 L8 4 L0 8 Z" {fill} />
        </marker>
      {/each}
    </defs>
    <g transform={cameraTransform(camera)} data-testid="arch-world">
      {#each layout.bands as band (band.key)}
        <g class="band" data-testid="arch-band" data-band={band.key}>
          <rect x="0" y={band.y} width={layout.width} height={band.height} rx="8" />
          <text class="band-label" x="14" y={band.y + 24} data-testid="arch-row-label">{clipText(band.label, 17)}</text>
          <text class="band-count" x="14" y={band.y + 40}>{bandCount(band.count, band.outside)}</text>
          <title>{band.label}</title>
        </g>
      {/each}
      {#each layout.lines as line (line.key)}
        {@const stroke = lineStroke(line)}
        <g
          class={callClass(line)}
          role="button"
          tabindex="0"
          aria-label={line.label}
          aria-pressed={line.key === edgeId}
          data-call-from={line.from}
          data-call-to={line.to}
          data-testid="arch-call"
          onkeydown={(event) => entered(event, { edge: { from: line.from, to: line.to } })}
        >
          <path
            class="edge {stroke}"
            d={line.path}
            stroke-width={line.added ? line.weight + 0.4 : line.weight}
            marker-end="url(#{uid}-{marker(line, stroke)})"
            data-testid="arch-edge"
            data-kind={line.kind}
            data-bypass={line.bypass ? "true" : "false"}
            data-added={line.added ? "true" : "false"}
            data-gone={line.gone ? "true" : "false"}
            data-upward={line.upward ?? "none"}
          />
          <path class="hit" d={line.path}><title>{line.label}</title></path>
          {#if line.gone}
            <text class="gone-label" x={line.mid.x + 7} y={line.mid.y} data-testid="arch-edge-removed">removed</text>
          {/if}
          {#if line.added && (line.bypass || line.upward !== null)}
            <g transform="translate({line.mid.x} {line.mid.y})" data-testid="arch-edge-breaks">
              <circle r="8" fill={line.upward === "points" ? "var(--color-warning)" : "var(--color-error)"} />
              <text class="breaks-mark" y="4" text-anchor="middle">!</text>
            </g>
          {/if}
        </g>
      {/each}
      {#each tiles as tile (tile.id)}
        {@const tone = tileTone(tile, overlays.change)}
        {@const meta = tileMeta(tile, overlays)}
        <g
          class={tileClass(tile, tone)}
          transform="translate({tile.x} {tile.y})"
          role="button"
          tabindex="0"
          aria-label={tile.flag ? `${tileName(tile)}, ${UPWARD[tile.flag].flag}` : tileName(tile)}
          aria-pressed={tile.id === part}
          data-testid="arch-tile"
          data-part={tile.id}
          data-tone={tone}
          data-door={tile.door ? "true" : null}
          onkeydown={(event) => entered(event, tile.id === part ? null : { part: tile.id })}
        >
          <rect width={tile.w} height={tile.h} rx={tile.outside ? tile.h / 2 : 7} />
          {#if overlays.docs && !tile.outside && !tile.door}
            <line
              class="fresh-bar"
              x1="1.5"
              y1="6"
              x2="1.5"
              y2={tile.h - 6}
              stroke={tile.freshness ? FRESHNESS_BAR[tile.freshness] : "var(--color-border)"}
              data-testid="arch-tile-fresh"
              data-freshness={tile.freshness ?? "none"}
            />
          {/if}
          {#if tone === "new" && overlays.change?.lens === "pr"}
            <g transform="translate({tile.w - 30} -8)" data-testid="arch-tile-new">
              <rect class="new-badge" width="30" height="15" rx="4" />
              <text class="new-mark" x="15" y="11" text-anchor="middle">new</text>
            </g>
          {/if}
          {#if tile.flag && tone !== "gone"}
            <circle cx={tile.w - 8} cy="8" r="3.5" fill={UPWARD[tile.flag].color} data-testid="arch-tile-flag" data-flag={tile.flag} />
          {/if}
          <text class="tile-label" x={tile.w / 2} y={labelY(tile)} text-anchor="middle">{clipText(tile.label, labelMax(tile))}</text>
          {#each meta.rows as row, index (index)}
            <text
              class="tile-meta"
              x={tile.w / 2}
              y={labelY(tile) + 15 + index * META_LINE}
              text-anchor="middle"
              style:fill={row.tone ? TONE_FILL[row.tone] : null}
              data-testid="arch-tile-meta">{clipText(row.text, metaMax(tile))}</text
            >
          {/each}
          <title>{tileName(tile)}{meta.title ? `, ${meta.title}` : ""}</title>
        </g>
      {/each}
    </g>
  </svg>

  <div class="absolute top-3 flex items-center overflow-hidden rounded-md border border-border bg-surface text-[12px] text-fg-2" style:right="{reserveRight + 12}px" data-map-control>
    <button type="button" class="border-r border-border px-2.5 py-1 hover:bg-hover" title="Zoom out (-)" aria-label="Zoom out" onclick={() => move(zoomStep(camera, visible, -1, floor))}>−</button>
    <span class="min-w-12 border-r border-border px-2 text-center font-mono text-[11px] text-fg-3" data-testid="arch-zoom">{zoomPercent(camera)}</span>
    <button type="button" class="border-r border-border px-2.5 py-1 hover:bg-hover" title="Zoom in (+)" aria-label="Zoom in" onclick={() => move(zoomStep(camera, visible, 1, floor))}>+</button>
    <button type="button" class="px-2.5 py-1 hover:bg-hover" title="Fit to screen (0)" onclick={fit} data-testid="arch-fit">Fit</button>
  </div>

  {#if !mini.whole}
    <div
      class="absolute bottom-3 overflow-hidden rounded-lg border border-border bg-surface/90"
      style="width:{MINI.width}px;height:{MINI.height}px;right:{reserveRight + 12}px"
      data-map-control
      data-testid="arch-minimap"
    >
      <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions (a pointer shortcut; the zoom buttons and the 0 key reach every part of the map) -->
      <svg width={MINI.width} height={MINI.height} onclick={jumped}>
        {#each tiles as tile (tile.id)}
          <rect class="mini-tile" x={mini.ox + tile.x * mini.scale} y={mini.oy + tile.y * mini.scale} width={tile.w * mini.scale} height={tile.h * mini.scale} rx="1" />
        {/each}
        <rect class="mini-view" x={mini.view.x} y={mini.view.y} width={mini.view.width} height={mini.view.height} />
      </svg>
    </div>
  {/if}
</div>

<style>
  .arch-canvas {
    background:
      radial-gradient(circle, color-mix(in srgb, var(--color-fg) 6%, transparent) 1px, transparent 1.2px) 0 0 / 22px 22px,
      var(--color-bg);
  }
  .band rect {
    fill: color-mix(in srgb, var(--color-fg) 2%, transparent);
  }
  .band-label {
    fill: var(--color-fg-3);
    font: 500 12px var(--font-sans);
  }
  .band-count {
    fill: var(--color-muted);
    font: 11px var(--font-sans);
  }
  .edge {
    fill: none;
    stroke: var(--color-muted);
    stroke-opacity: 0.85;
  }
  .big .edge.plain {
    stroke-opacity: 0.6;
  }
  .edge.bad {
    stroke: var(--color-error);
    stroke-opacity: 1;
    stroke-dasharray: 6 5;
  }
  .edge.add {
    stroke: var(--color-success);
    stroke-opacity: 1;
  }
  .edge.up {
    stroke: var(--color-error);
    stroke-opacity: 1;
  }
  .edge.warn {
    stroke: var(--color-warning);
    stroke-opacity: 1;
  }
  .edge.gone {
    stroke: var(--color-muted);
    stroke-opacity: 1;
    stroke-dasharray: 3 4;
  }
  .call.base {
    opacity: 0.45;
  }
  .gone-label {
    fill: var(--color-fg-3);
    font: 11px var(--font-sans);
  }
  .breaks-mark {
    fill: var(--color-bg);
    font: 700 11px var(--font-sans);
  }
  .tile.new rect.new-badge,
  .tile.new:hover rect.new-badge,
  .tile.new.sel rect.new-badge,
  .tile.new.sel:hover rect.new-badge,
  .tile.new.hit rect.new-badge,
  .tile.new:focus-visible rect.new-badge {
    fill: var(--color-success);
    stroke: none;
  }
  .new-mark {
    fill: var(--color-bg);
    font: 700 10px var(--font-sans);
  }
  .fresh-bar {
    stroke-width: 3;
    stroke-linecap: round;
  }
  .call {
    cursor: pointer;
    outline: none;
  }
  .call .hit {
    fill: none;
    stroke: transparent;
    stroke-width: 10;
  }
  .call.dim {
    opacity: 0.07;
  }
  .call.hot .edge.plain {
    stroke: var(--color-fg-3);
    stroke-opacity: 1;
  }
  .call.sel .edge {
    stroke: var(--color-fg);
    stroke-opacity: 1;
    stroke-width: 2.4;
  }
  .call:focus-visible .hit {
    stroke: color-mix(in srgb, var(--color-accent) 35%, transparent);
  }
  .tile rect {
    fill: var(--color-surface);
    stroke: var(--color-border);
    stroke-width: 1;
  }
  .tile.changed rect {
    fill: color-mix(in srgb, var(--color-emphasis) 7%, var(--color-surface));
    stroke: var(--color-emphasis);
    stroke-width: 1.6;
  }
  .tile.new rect {
    fill: color-mix(in srgb, var(--color-success) 7%, var(--color-surface));
    stroke: var(--color-success);
    stroke-width: 1.6;
  }
  .tile.gone rect {
    fill: none;
    stroke: var(--color-muted);
    stroke-dasharray: 4 3;
  }
  .tile.gone .tile-label {
    fill: var(--color-muted);
    text-decoration: line-through;
  }
  .tile.moved rect {
    stroke: var(--color-warning);
    stroke-width: 1.4;
  }
  .tile.importing rect {
    stroke: color-mix(in srgb, var(--color-info) 45%, transparent);
    stroke-dasharray: 2 2;
  }
  .tile.outside rect,
  .tile.door rect {
    fill: none;
    stroke-dasharray: 4 3;
  }
  .tile.door .tile-label {
    fill: var(--color-fg-2);
    font-weight: 500;
  }
  .tile-label {
    fill: var(--color-fg);
    font: 600 12.5px var(--font-sans);
  }
  .tile.outside .tile-label {
    fill: var(--color-fg-2);
    font-weight: 500;
  }
  .tile-meta {
    fill: var(--color-fg-3);
    font: 11px var(--font-sans);
  }
  .mini-tile {
    fill: var(--color-border);
  }
  .mini-view {
    fill: none;
    stroke: var(--color-accent);
    stroke-width: 1.2;
  }
  .tile {
    cursor: pointer;
    outline: none;
  }
  .tile:hover rect {
    stroke: var(--color-muted);
  }
  .tile.dim {
    opacity: 0.2;
  }
  .tile.hit rect {
    stroke: var(--color-accent);
    stroke-width: 1.6;
  }
  .tile.sel rect,
  .tile.sel:hover rect {
    stroke: var(--color-fg);
    stroke-width: 2;
  }
  .tile:focus-visible rect {
    stroke: var(--color-accent);
    stroke-width: 2;
  }
</style>

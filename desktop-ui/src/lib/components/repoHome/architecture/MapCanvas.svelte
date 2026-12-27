<script lang="ts">
  import type { Attachment } from "svelte/attachments";
  import type { PillTone } from "$lib/pillTone";
  import { META_LINE, type LineModel, type MapLayout, type TileModel } from "./archLayout";
  import { clipText, tileMeta, tileTone, type Overlays } from "./archText";
  import {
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

  interface Props {
    layout: MapLayout;
    overlays: Overlays;
  }
  const { layout, overlays }: Props = $props();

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

  const view = $derived({ width, height });
  const fitKey = $derived(`${layout.bounds.x},${layout.bounds.y},${layout.bounds.width},${layout.bounds.height}`);
  const fitted = $derived(fitCamera(layout.bounds, view));
  const floor = $derived(Math.min(MIN_ZOOM, fitted.k));
  const camera = $derived(moved !== null && moved.key === fitKey ? moved.camera : fitted);
  const mini = $derived(minimap(layout.bounds, camera, view));
  const tiles = $derived(layout.bands.flatMap((band) => band.tiles));

  function move(next: Camera) {
    moved = { key: fitKey, camera: next };
  }

  function fit() {
    moved = null;
  }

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
    drag = { x: event.clientX, y: event.clientY, camera, panning: false };
    event.currentTarget.setPointerCapture?.(event.pointerId);
  }

  function dragged(event: PointerEvent) {
    if (!drag) return;
    const dx = event.clientX - drag.x;
    const dy = event.clientY - drag.y;
    if (!drag.panning && Math.abs(dx) + Math.abs(dy) <= DRAG_SLOP) return;
    drag.panning = true;
    move(panBy(drag.camera, dx, dy));
  }

  function released() {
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
    else if (event.key === "+" || event.key === "=") move(zoomStep(camera, view, 1, floor));
    else if (event.key === "-") move(zoomStep(camera, view, -1, floor));
    else return;
    event.preventDefault();
  }

  function jumped(event: MouseEvent & { currentTarget: SVGSVGElement }) {
    const box = event.currentTarget.getBoundingClientRect();
    move(centreAt(camera, minimapToWorld(mini, { x: event.clientX - box.left, y: event.clientY - box.top }), view));
  }

  const lineStroke = (line: LineModel) => {
    if (line.bypass) return "bad";
    return line.added ? "add" : "plain";
  };

  const labelMax = (tile: TileModel) => (tile.w > 150 ? 20 : 17);
  const metaMax = (tile: TileModel) => Math.floor((tile.w - 12) / 5.8);
  const labelY = (tile: TileModel) => (tile.h - (layout.metaRows - 1) * META_LINE) / 2 - 3;
  const bandCount = (count: number, outside: boolean) => {
    if (outside) return count === 1 ? "1 system" : `${count} systems`;
    return count === 1 ? "1 part" : `${count} parts`;
  };
</script>

<svelte:window onkeydown={keyed} />

<!-- svelte-ignore a11y_no_static_element_interactions (pointer pan and wheel zoom surface; the zoom buttons and the 0, + and - keys do the same) -->
<div
  class="arch-canvas relative h-full w-full touch-none select-none overflow-hidden {drag?.panning ? 'cursor-grabbing' : 'cursor-grab'}"
  bind:clientWidth={width}
  bind:clientHeight={height}
  {@attach wheel}
  onpointerdown={pressed}
  onpointermove={dragged}
  onpointerup={released}
  onpointercancel={released}
  data-testid="arch-graph"
>
  <svg class="absolute inset-0 h-full w-full {layout.big ? 'big' : ''}" role="img" aria-label="How the parts call each other" data-testid="arch-svg">
    <defs>
      {#each [["plain", "var(--color-muted)"], ["bad", "var(--color-error)"], ["add", "var(--color-success)"]] as [name, fill] (name)}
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
        <path
          class="edge {stroke}"
          d={line.path}
          stroke-width={line.added ? line.weight + 0.4 : line.weight}
          marker-end="url(#{uid}-{stroke})"
          data-testid="arch-edge"
          data-kind={line.kind}
          data-bypass={line.bypass ? "true" : "false"}
          data-added={line.added ? "true" : "false"}
        ><title>{line.label}</title></path>
      {/each}
      {#each tiles as tile (tile.id)}
        {@const tone = tileTone(tile, overlays.overlay)}
        {@const meta = tileMeta(tile, overlays)}
        <g
          class="tile {tile.outside ? 'outside' : tone}"
          transform="translate({tile.x} {tile.y})"
          data-testid="arch-tile"
          data-part={tile.id}
          data-tone={tone}
        >
          <rect width={tile.w} height={tile.h} rx={tile.outside ? tile.h / 2 : 7} />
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
          <title>{tile.label === tile.id ? tile.id : `${tile.label} (${tile.id})`}{meta.title ? `, ${meta.title}` : ""}</title>
        </g>
      {/each}
    </g>
  </svg>

  <div class="absolute right-3 top-3 flex items-center overflow-hidden rounded-md border border-border bg-surface text-[12px] text-fg-2" data-map-control>
    <button type="button" class="border-r border-border px-2.5 py-1 hover:bg-hover" title="Zoom out (-)" aria-label="Zoom out" onclick={() => move(zoomStep(camera, view, -1, floor))}>−</button>
    <span class="min-w-12 border-r border-border px-2 text-center font-mono text-[11px] text-fg-3" data-testid="arch-zoom">{zoomPercent(camera)}</span>
    <button type="button" class="border-r border-border px-2.5 py-1 hover:bg-hover" title="Zoom in (+)" aria-label="Zoom in" onclick={() => move(zoomStep(camera, view, 1, floor))}>+</button>
    <button type="button" class="px-2.5 py-1 hover:bg-hover" title="Fit to screen (0)" onclick={fit} data-testid="arch-fit">Fit</button>
  </div>

  <p class="pointer-events-none absolute bottom-2 left-3 m-0 text-[11px] text-muted">Drag to pan, scroll to zoom, <kbd>0</kbd> to fit</p>

  {#if !mini.whole}
    <div
      class="absolute bottom-3 right-3 overflow-hidden rounded-lg border border-border bg-surface/90"
      style="width:{MINI.width}px;height:{MINI.height}px"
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
  .tile.importing rect {
    stroke: color-mix(in srgb, var(--color-info) 45%, transparent);
    stroke-dasharray: 2 2;
  }
  .tile.outside rect {
    fill: none;
    stroke-dasharray: 4 3;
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
</style>

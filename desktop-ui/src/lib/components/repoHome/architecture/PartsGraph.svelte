<script lang="ts">
  import Pill from "$lib/components/ui/Pill.svelte";
  import { LABEL_W, TILE_H, TILE_W, type MapLayout } from "./archLayout";
  import { filesText, tileBadges, tileTone, type Overlays } from "./archText";

  interface Props {
    layout: MapLayout;
    overlays: Overlays;
  }
  const { layout, overlays }: Props = $props();

  const TONE_CLASS = {
    changed: "border-emphasis bg-emphasis/10",
    importing: "border-info/60 bg-info/5",
    plain: "border-border bg-surface",
  } as const;

  const lineLook = (line: { bypass: boolean; added: boolean }) => {
    if (line.bypass) return { stroke: "var(--color-error)", marker: "url(#arch-arrow-bypass)" };
    if (line.added) return { stroke: "var(--color-emphasis)", marker: "url(#arch-arrow-added)" };
    return { stroke: "var(--color-ink-300)", marker: "url(#arch-arrow)" };
  };
</script>

<div class="overflow-x-auto" data-testid="arch-graph">
  <div class="relative flex-none" style="width:{layout.width}px;height:{layout.height}px">
    <svg
      class="pointer-events-none absolute inset-0"
      width={layout.width}
      height={layout.height}
      viewBox="0 0 {layout.width} {layout.height}"
      role="img"
      aria-label="How the parts call each other"
    >
      <defs>
        <marker id="arch-arrow" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
          <path d="M0 0 L8 4 L0 8 Z" fill="var(--color-ink-300)" />
        </marker>
        <marker id="arch-arrow-bypass" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
          <path d="M0 0 L8 4 L0 8 Z" fill="var(--color-error)" />
        </marker>
        <marker id="arch-arrow-added" viewBox="0 0 8 8" refX="7" refY="4" markerWidth="6" markerHeight="6" orient="auto-start-reverse">
          <path d="M0 0 L8 4 L0 8 Z" fill="var(--color-emphasis)" />
        </marker>
      </defs>
      {#each layout.lines as line (line.key)}
        {@const look = lineLook(line)}
        <path
          d={line.path}
          fill="none"
          stroke={look.stroke}
          stroke-width={line.added ? 2 : 1.5}
          stroke-dasharray={line.bypass ? "6 6" : undefined}
          marker-end={look.marker}
          data-testid="arch-edge"
          data-bypass={line.bypass ? "true" : "false"}
          data-added={line.added ? "true" : "false"}
        ><title>{line.label}</title></path>
      {/each}
    </svg>
    {#each layout.rows as row (row.key)}
      <div
        class="absolute left-0 flex items-center pr-3 text-[11px] font-medium uppercase tracking-wider text-fg-3"
        style="top:{row.y}px;width:{LABEL_W}px;height:{TILE_H}px"
        data-testid="arch-row-label"
      >
        <span class="truncate">{row.label}</span>
      </div>
      {#each row.tiles as tile (tile.id)}
        {@const tone = tileTone(tile, overlays.overlay)}
        <div
          class="absolute flex flex-col items-center justify-center gap-1 overflow-hidden rounded-lg border px-2 text-center {tile.outside
            ? 'border-dashed border-border bg-transparent'
            : TONE_CLASS[tone]}"
          style="left:{tile.x}px;top:{tile.y}px;width:{TILE_W}px;height:{TILE_H}px"
          data-testid="arch-tile"
          data-part={tile.id}
          data-tone={tone}
        >
          <span class="max-w-full truncate text-[13px] font-semibold text-fg" title={tile.id}>{tile.label}</span>
          {#if tile.outside}
            <span class="text-[11px] text-muted">outside system</span>
          {:else}
            {@const badges = tileBadges(tile, overlays)}
            <span class="flex max-w-full flex-wrap items-center justify-center gap-1">
              {#if badges.length === 0 && tile.files !== null}
                <span class="text-[11px] text-fg-3">{filesText(tile.files)}</span>
              {/if}
              {#each badges as badge (badge.text)}
                <Pill tone={badge.tone}>{badge.text}</Pill>
              {/each}
            </span>
          {/if}
        </div>
      {/each}
    {/each}
  </div>
</div>

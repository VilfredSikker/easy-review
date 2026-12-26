<script lang="ts">
  import type { Pillar, TourView } from "$lib/pageTypes";
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { tabsResource } from "$lib/stores/tabsResource.svelte";
  import { getNavigator } from "$lib/nav/navigator";
  import { isTabRoute } from "$lib/nav/routes";
  import { shortAge } from "$lib/relativeTime";

  const nav = getNavigator();

  interface Props {
    tour?: TourView | null;
    onpillar?: (id: string) => void;
  }

  const { tour: tourOverride, onpillar }: Props = $props();
  const tour = $derived(tourOverride !== undefined ? tourOverride : (pageView.current?.tour ?? null));
  const pillars = $derived(tour?.available ? tour.pillars : []);
  const age = $derived(tour?.createdAt ? shortAge(tour.createdAt) : "");

  /** One line for the list: the pillar's summary, or the first line of its
   *  description on a tour written before pillars had one, with the inline
   *  markdown marks dropped since the row truncates rather than renders. */
  function summaryLine(p: Pillar): string {
    const source = p.summaryMarkdown?.trim() || p.descriptionMarkdown;
    const first = source.split(/\n\s*\n/u)[0] ?? "";
    return first
      .replace(/\[([^\]]+)\]\([^)]*\)/gu, "$1")
      .replace(/[`*_]/gu, "")
      .replace(/\s+/gu, " ")
      .trim();
  }

  function progress(p: Pillar): number {
    return p.totalCount > 0 ? Math.min(1, p.reviewedCount / p.totalCount) : 0;
  }

  const tourAvailable = $derived(nav.pageAvailable("tour"));
  const tab = $derived.by(() => {
    const route = nav.current;
    return route && isTabRoute(route) ? route.tab : tabsResource.activeKey;
  });

  function tourHref(pillar?: string): string | undefined {
    if (!tourAvailable || tab === null) return undefined;
    return nav.href({ to: "tour", tab, ...(pillar ? { pillar } : {}) });
  }
</script>

<section aria-label="Tour" data-testid="overview-tour">
  <div class="mb-2.5 flex items-center gap-2.5">
    <h2 class="m-0 text-[11px] font-medium uppercase tracking-[.06em] text-fg-3">Tour</h2>
    {#if tour?.available && !tour.fresh}
      <span
        class="inline-flex h-5 items-center rounded-[5px] bg-warning/14 px-[7px] text-[11px] font-medium text-warning"
        title="The tour was generated for an older diff"
      >stale</span>
    {:else if tour?.available && age}
      <span class="mono text-[11px] text-fg-3">fresh · {age}</span>
    {/if}
    <span class="flex-1"></span>
    {#if tour?.available}
      <a
        class="inline-flex h-7 items-center gap-1.5 rounded-[7px] border border-border bg-surface px-2.5 text-[12.5px] font-medium text-fg hover:border-fg-3 aria-disabled:opacity-60"
        href={tourHref()}
        aria-disabled={!tourAvailable}
      >Start tour <kbd class="mono text-[10px] text-fg-3">2</kbd></a>
    {/if}
  </div>

  {#if pillars.length === 0}
    <div class="flex flex-wrap items-center gap-3 rounded-[10px] border border-line bg-surface px-4 py-3.5 text-[12.5px] text-fg-3">
      <span class="flex-1">No tour for this diff yet.</span>
      <button
        type="button"
        class="inline-flex h-7 items-center rounded-[7px] border border-border bg-surface px-2.5 text-[12.5px] font-medium text-fg hover:border-fg-3"
        onclick={() => void app.cmd("generate_tour")}
      >Generate tour</button>
    </div>
  {:else}
    <div class="grid overflow-hidden rounded-[10px] border border-line bg-surface {tour?.fresh ? '' : 'opacity-[.72]'}">
      {#each pillars as pillar, i (pillar.id)}
        <a
          class="grid grid-cols-[34px_minmax(0,1fr)_auto] items-center gap-3 border-t border-line px-4 py-3 text-left first:border-t-0 [&[href]]:hover:bg-hover"
          data-testid="overview-tour-row"
          href={tourHref(pillar.id)}
          aria-disabled={!tourAvailable}
          onclick={(e) => {
            if (tourAvailable && e.button === 0 && !(e.metaKey || e.ctrlKey || e.shiftKey || e.altKey)) onpillar?.(pillar.id);
          }}
        >
          <span class="mono text-[11px] text-fg-3">{i + 1} / {pillars.length}</span>
          <span class="min-w-0">
            <span class="block font-medium text-fg">{pillar.title}</span>
            <span class="block truncate text-[12px] text-fg-2">{summaryLine(pillar)}</span>
          </span>
          <span class="flex items-center gap-2">
            <span class="mono text-[11px] text-fg-3">{pillar.reviewedCount}/{pillar.totalCount}</span>
            <span class="block h-1 w-16 overflow-hidden rounded-sm bg-hairline" aria-hidden="true">
              <i class="block h-full rounded-[inherit] bg-add-fg transition-[width] duration-200" style:width="{progress(pillar) * 100}%"></i>
            </span>
          </span>
        </a>
      {/each}
    </div>
  {/if}
</section>

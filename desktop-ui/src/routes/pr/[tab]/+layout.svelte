<script lang="ts">
  import type { Snippet } from "svelte";
  import { navigating, page } from "$app/state";
  import { resolve } from "$app/paths";
  import { goto } from "$app/navigation";
  import FlatDiffView from "$lib/components/FlatDiffView.svelte";
  import { hiddenLayerStyle } from "$lib/reviewLayerStyle";
  import { PageVisits, PrTab, type PrPage, pageViewFor, parseTab, prPageOf, setPrTab, tourDrawable } from "$lib/pages/prTab";
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { resources } from "$lib/stores/resourceStore";
  import { tabsResource } from "$lib/stores/tabsResource.svelte";

  const { children }: { children: Snippet } = $props();

  const prTab = new PrTab({
    store: resources,
    tab: () => parseTab(page.params.tab),
    tabs: () => tabsResource,
    view: () => pageView.current,
  });
  setPrTab(prTab);

  const visits = new PageVisits();
  const routed = $derived(prPageOf(page.route.id));
  const asked = $derived(navigating.to?.params?.tab === page.params.tab ? prPageOf(navigating.to?.route.id ?? null) : null);
  const current = $derived(asked ?? routed);
  const kept = $derived(visits.see(prTab.tab, current));
  const shown = $derived(prTab.state);
  const tourView = $derived(shown.kind === "open" ? pageViewFor(shown.view, "tour") : null);
  const diffView = $derived(shown.kind === "open" ? pageViewFor(shown.view, "diff") : null);
  const tabParam = $derived(page.params.tab ?? "");

  function switchPage(event: MouseEvent, target: PrPage) {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    void goto(resolve(`/pr/[tab]/${target}`, { tab: tabParam }));
  }
</script>

<div class="h-screen flex flex-col bg-ink-900 text-ink-50 overflow-hidden" data-testid="pr-preview">
  <header class="h-10 px-3 flex items-center gap-3 border-b border-hairline bg-ink-870 shrink-0 text-sm">
    <a href={resolve("/")} class="text-fg-3 hover:text-fg" data-testid="preview-exit">Easy Review</a>
    <span class="text-fg-3">Preview: new page structure</span>
    <nav class="flex gap-1" aria-label="Review pages">
      {#each ["tour", "diff"] as const as target (target)}
        <a
          href={resolve(`/pr/[tab]/${target}`, { tab: tabParam })}
          onclick={(event) => switchPage(event, target)}
          class="rounded px-2 py-0.5 {current === target ? 'bg-hover text-fg' : 'text-fg-3 hover:text-fg'}"
          aria-current={current === target ? "page" : undefined}
          data-testid="preview-link-{target}"
        >{target === "tour" ? "Tour" : "Diff"}</a>
      {/each}
    </nav>
  </header>

  {#if shown.kind === "missing"}
    <main class="flex-1 flex items-center justify-center p-8" data-testid="tab-not-open">
      <div class="max-w-md text-center">
        <h1 class="text-base font-medium text-fg-1">Tab {tabParam} is not open</h1>
        <p class="mt-2 text-sm text-fg-3">Open it from the side menu, or go back to the review.</p>
        <a href={resolve("/")} class="mt-4 inline-block text-sm text-accent">Back to Easy Review</a>
      </div>
    </main>
  {:else if shown.kind === "loading"}
    <main class="flex-1 flex items-center justify-center p-8 text-sm text-fg-3" aria-busy="true" data-testid="pr-loading">Loading the tab...</main>
  {:else if shown.kind === "background"}
    <main class="flex-1 flex items-center justify-center p-8" data-testid="tab-in-background">
      <div class="max-w-md text-center">
        <h1 class="text-base font-medium text-fg-1">Tab {tabParam} is open behind another tab</h1>
        <button type="button" class="mt-4 text-sm text-accent" onclick={() => void app.cmd("select_tab", { idx: shown.idx })}>Bring it forward</button>
      </div>
    </main>
  {:else}
    {#if current === routed}
      {@render children()}
    {/if}
    <div class="grid flex-1 min-w-0 min-h-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)]">
      {#each kept as kind (kind)}
        {@const hidden = kind !== current}
        <div
          class="[grid-area:1/1] flex min-w-0 min-h-0"
          style={hiddenLayerStyle(hidden)}
          inert={hidden}
          aria-hidden={hidden}
          data-testid="pr-view-{kind}"
        >
          {#if kind === "tour" && !tourDrawable(shown.view)}
            <div class="flex-1 flex items-center justify-center p-8 text-sm text-fg-3" data-testid="tour-needs-branch">
              <div class="max-w-md text-center">
                <p>The tour covers the branch diff, and this tab shows {shown.view.mode} changes.</p>
                <button type="button" class="mt-4 text-accent" onclick={() => void app.cmd("set_mode", { mode: "branch" })}>Show the branch diff</button>
              </div>
            </div>
          {:else if kind === "tour" && !(shown.view.tour?.available ?? false)}
            <div class="flex-1 flex items-center justify-center p-8 text-sm text-fg-3" data-testid="tour-missing">No tour for this diff yet.</div>
          {:else}
            <FlatDiffView view={kind === "tour" ? tourView : diffView} />
          {/if}
        </div>
      {/each}
    </div>
  {/if}
</div>

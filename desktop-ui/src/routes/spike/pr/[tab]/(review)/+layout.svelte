<script lang="ts">
  import { SvelteSet } from "svelte/reactivity";
  import { navigating, page } from "$app/state";
  import { resolve } from "$app/paths";
  import { goto, onNavigate } from "$app/navigation";
  import type { LayoutProps } from "./$types";
  import FlatDiffView from "$lib/components/FlatDiffView.svelte";
  import DiffList from "$lib/diffList/DiffList.svelte";
  import { hiddenLayerStyle } from "$lib/reviewLayerStyle";
  import { ListGate } from "$lib/pages/listGate.svelte";
  import { PR_PAGES, getPrTab, keptPages, pageViewFor, prPageOf, tourDrawable, visitKey, type PrPage } from "$lib/pages/prTab";
  import type { PageView } from "$lib/pageTypes";
  import { app } from "$lib/stores/app.svelte";
  import { annotationsKey } from "$lib/stores/annotationsAdapter";
  import { diffKey } from "$lib/stores/diffAdapter";
  import { resources } from "$lib/stores/resourceStore";
  import { reviewedKey } from "$lib/stores/reviewedAdapter";

  const { children, params }: LayoutProps = $props();

  const prTab = getPrTab();
  const visited = new SvelteSet<string>();
  const routed = $derived(prPageOf(page.route.id));
  const asked = $derived(navigating.to?.params?.tab === params.tab ? prPageOf(navigating.to?.route.id) : null);
  const current = $derived(asked ?? routed);
  const kept = $derived(keptPages(prTab.tab, visited));

  const initial = prPageOf(page.route.id);
  if (initial !== null) visited.add(visitKey(prTab.tab, initial));
  onNavigate((navigation) => {
    const target = prPageOf(navigation.to?.route.id);
    if (target !== null) visited.add(visitKey(prTab.tab, target));
  });

  const gateFor = (kind: PrPage) =>
    new ListGate<PageView | null>(
      {
        store: resources,
        visible: () => current === kind,
        tab: () => prTab.tab,
        keys: (tab) => [diffKey(tab), annotationsKey(tab), reviewedKey(tab)],
        value: () => (prTab.view === null ? null : pageViewFor(prTab.view, kind)),
      },
      null,
    );
  const gates: Record<PrPage, ListGate<PageView | null>> = { tour: gateFor("tour"), diff: gateFor("diff") };

  function show(target: PrPage) {
    if (target === current) return;
    const tab = params.tab;
    void goto(target === "tour" ? resolve("/spike/pr/[tab]/(review)/tour", { tab }) : resolve("/spike/pr/[tab]/(review)/diff", { tab }));
  }

  function switchPage(event: MouseEvent, target: PrPage) {
    if (event.button !== 0 || event.metaKey || event.ctrlKey || event.shiftKey || event.altKey) return;
    event.preventDefault();
    show(target);
  }

  function onkeydown(event: KeyboardEvent) {
    if (event.metaKey || event.ctrlKey || event.altKey || event.repeat) return;
    if (event.target instanceof HTMLElement && event.target.closest("input, textarea, [contenteditable]")) return;
    if (event.key === "2") show("tour");
    else if (event.key === "3") show("diff");
    else return;
    event.preventDefault();
  }
</script>

<svelte:window {onkeydown} />

<div class="h-screen flex flex-col bg-ink-900 text-ink-50 overflow-hidden" data-testid="pr-preview">
  <header class="h-10 px-3 flex items-center gap-3 border-b border-hairline bg-ink-870 shrink-0 text-sm">
    <a href={resolve("/")} class="text-fg-3 hover:text-fg" data-testid="preview-exit">Easy Review</a>
    <span class="text-fg-3">Preview: new page structure</span>
    <nav class="flex gap-1" aria-label="Review pages">
      {#each PR_PAGES as target (target)}
        <a
          href={target === "tour" ? resolve("/spike/pr/[tab]/(review)/tour", { tab: params.tab }) : resolve("/spike/pr/[tab]/(review)/diff", { tab: params.tab })}
          onclick={(event) => switchPage(event, target)}
          class="rounded px-2 py-0.5 {current === target ? 'bg-hover text-fg' : 'text-fg-3 hover:text-fg'}"
          aria-current={current === target ? "page" : undefined}
          data-testid="preview-link-{target}"
        >{target === "tour" ? "Tour" : "Diff"}</a>
      {/each}
    </nav>
  </header>

  {#if current === routed}
    {@render children()}
  {/if}
  <div class="grid flex-1 min-w-0 min-h-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)]">
    {#each kept as kind (kind)}
      {@const hidden = kind !== current}
      {@const gate = gates[kind]}
      {@const view = gate.value}
      <div
        class="[grid-area:1/1] flex min-w-0 min-h-0"
        style={hiddenLayerStyle(hidden)}
        inert={hidden}
        aria-hidden={hidden}
        data-testid="pr-view-{kind}"
        data-keys-held={gate.held}
      >
        {#if view === null}
          <div class="flex-1 flex items-center justify-center p-8 text-sm text-fg-3" aria-busy="true" data-testid="pr-loading">Loading the tab...</div>
        {:else if kind === "tour" && !tourDrawable(prTab.view ?? view)}
          <div class="flex-1 flex items-center justify-center p-8 text-sm text-fg-3" data-testid="tour-needs-branch">
            <div class="max-w-md text-center">
              <p>The tour covers the branch diff, and this tab shows {(prTab.view ?? view).mode} changes.</p>
              <button type="button" class="mt-4 text-accent" onclick={() => void app.cmd("set_mode", { mode: "branch" })}>Show the branch diff</button>
            </div>
          </div>
        {:else if kind === "tour" && !(view.tour?.available ?? false)}
          <div class="flex-1 flex items-center justify-center p-8 text-sm text-fg-3" data-testid="tour-missing">No tour for this diff yet.</div>
        {:else}
          <div class="flex flex-1 min-w-0 min-h-0" data-list={kind}>
            <DiffList name={kind} visible={!hidden}>
              <FlatDiffView {view} active={!hidden} />
            </DiffList>
          </div>
        {/if}
      </div>
    {/each}
  </div>
</div>

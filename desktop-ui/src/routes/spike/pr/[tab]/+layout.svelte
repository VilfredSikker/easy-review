<script lang="ts">
  import { page } from "$app/state";
  import { resolve } from "$app/paths";
  import { afterNavigate, goto } from "$app/navigation";
  import type { Attachment } from "svelte/attachments";
  import type { LayoutProps } from "./$types";
  import { TAB_ROUTE, parseTab, prPageOf, prTabState, setPrTab, type PrPage } from "$lib/pages/prTab";
  import { app } from "$lib/stores/app.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { tabsResource } from "$lib/stores/tabsResource.svelte";

  const { children, params }: LayoutProps = $props();

  let synced = $state<number | null>(null);
  let refused = $state<string | null>(null);
  const tab = $derived(parseTab(params.tab));
  const tabState = $derived(prTabState(tab, tabsResource, synced));

  setPrTab({
    get tab() {
      return tab;
    },
    get state() {
      return tabState;
    },
    get view() {
      return tabState.kind === "open" ? pageView.current : null;
    },
  });

  afterNavigate((navigation) => {
    synced = null;
    refused = null;
    if (navigation.to?.route.id === TAB_ROUTE) void goto(resolve("/spike/pr/[tab]/(review)/tour", { tab: params.tab }), { replace: true });
  });

  const markSynced = (key: number): Attachment => () => {
    synced = key;
  };

  const selectTab = (idx: number): Attachment => () => {
    app.cmd("select_tab", { idx })?.catch((e: unknown) => {
      refused = String(e);
    });
  };

  const followActive = (active: number): Attachment => () => {
    const key = String(active);
    const target: PrPage = prPageOf(page.route.id) ?? "tour";
    void goto(target === "tour" ? resolve("/spike/pr/[tab]/(review)/tour", { tab: key }) : resolve("/spike/pr/[tab]/(review)/diff", { tab: key }));
  };
</script>

{#if tabState.kind === "missing"}
  <main class="h-screen flex items-center justify-center p-8 bg-ink-900 text-ink-50" data-testid="tab-not-open">
    <div class="max-w-md text-center">
      <h1 class="text-base font-medium text-fg-1">Tab {params.tab} is not open</h1>
      <p class="mt-2 text-sm text-fg-3">Open it from the side menu, or go back to the review.</p>
      <a href={resolve("/")} class="mt-4 inline-block text-sm text-accent">Back to Easy Review</a>
    </div>
  </main>
{:else if tabState.kind === "loading"}
  <main class="h-screen flex items-center justify-center p-8 bg-ink-900 text-sm text-fg-3" aria-busy="true" data-testid="pr-loading">Loading the tab...</main>
{:else if tabState.kind === "selecting"}
  <main class="h-screen flex items-center justify-center p-8 bg-ink-900 text-sm text-fg-3" aria-busy="true" data-testid="tab-selecting" {@attach selectTab(tabState.idx)}>
    {refused === null ? "Opening the tab..." : `The tab did not open: ${refused}`}
  </main>
{:else if tabState.kind === "followed"}
  <main class="h-screen bg-ink-900" aria-busy="true" data-testid="tab-followed" {@attach followActive(tabState.active)}></main>
{:else}
  <div class="contents" {@attach markSynced(tabState.tab)}>
    {@render children()}
  </div>
{/if}

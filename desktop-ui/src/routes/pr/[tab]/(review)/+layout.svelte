<script lang="ts">
  import type { Snippet } from "svelte";
  import type { Attachment } from "svelte/attachments";
  import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
  import type { TabKey } from "$lib/protocol/generated/TabKey";
  import { getBackend } from "$lib/backend/backend";
  import { getNavigator, heldTabs } from "$lib/nav/navigator";
  import { getTabData } from "$lib/pages/tabData";
  import { tourPageState } from "$lib/pages/tourPage";
  import { getDiffLists, type DiffListName } from "$lib/diffList/diffLists.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import { layoutPanels } from "$lib/stores/layoutPanels.svelte";
  import { sessionResource } from "$lib/stores/sessionResource.svelte";
  import { diffKey } from "$lib/stores/diffAdapter";
  import { reviewedKey } from "$lib/stores/reviewedAdapter";
  import { annotationsKey, browserAnnotationsKey } from "$lib/stores/annotationsAdapter";
  import { hiddenLayerStyle } from "$lib/reviewLayerStyle";
  import DiffList from "$lib/diffList/DiffList.svelte";
  import FileTree from "$lib/components/FileTree.svelte";
  import FlatDiffView from "$lib/components/FlatDiffView.svelte";

  const { children }: { children: Snippet } = $props();

  const LISTS: readonly DiffListName[] = ["diff", "tour"];

  const backend = getBackend();
  const nav = getNavigator();
  const tab = getTabData();
  const lists = getDiffLists();
  const shownTab = $derived(tab.key !== null && heldTabs(backend.resources)?.active === tab.key ? tab.key : null);

  function writeFile(path: string): void {
    const key = tab.key;
    if (key === null) return;
    lists.list("diff").nav.wroteFile(key, path);
    void nav.go({ to: "diff", tab: key, file: path }, { replace: true, reset: false });
  }

  function writePillar(id: string): void {
    const key = tab.key;
    if (key === null) return;
    lists.list("tour").scroll.wrotePillar(key, id);
    void nav.go({ to: "tour", tab: key, pillar: id }, { replace: true, reset: false });
  }

  const page = $derived.by(() => {
    const route = nav.current;
    return route?.to === "tour" || route?.to === "diff" ? route.to : null;
  });
  const tourReady = $derived(tourPageState(pageView.current, sessionResource.features) === "ready");
  const shown = $derived<DiffListName | null>(page === "tour" && !tourReady ? null : page);

  const kept = $state<Record<DiffListName, boolean>>({ diff: false, tour: false });

  function keep(name: DiffListName): Attachment {
    return () => {
      kept[name] = true;
    };
  }

  function listKeys(name: DiffListName, key: TabKey | null): readonly ResourceKey[] {
    if (key === null) return [];
    const keys = [diffKey(key), reviewedKey(key), annotationsKey(key)];
    return name === "diff" ? [...keys, browserAnnotationsKey(key)] : keys;
  }
  const keys = $derived({ diff: listKeys("diff", tab.key), tour: listKeys("tour", tab.key) });
</script>

<div class="grid flex-1 min-w-0 min-h-0 grid-cols-[minmax(0,1fr)] grid-rows-[minmax(0,1fr)]" data-testid="review-layout">
  {#each LISTS as name (name)}
    {#if kept[name] || shown === name}
      {@const hidden = shown !== name}
      <div
        class="[grid-area:1/1] flex min-w-0 min-h-0"
        style={hiddenLayerStyle(hidden)}
        inert={hidden}
        aria-hidden={hidden}
        data-testid="review-layer-{name}"
        {@attach keep(name)}
      >
        <DiffList {name} visible={!hidden} keys={keys[name]}>
          {#if name === "diff"}
            <FileTree collapsed={!layoutPanels.tree} onjump={writeFile} />
          {/if}
          <FlatDiffView view={name} tab={shownTab} onpillar={writePillar} />
        </DiffList>
      </div>
    {/if}
  {/each}
  {@render children()}
</div>

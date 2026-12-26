<script lang="ts">
  import { untrack, type Component, type Snippet } from "svelte";
  import { createBackend, setBackend } from "$lib/backend/backend";
  import DiffList from "$lib/diffList/DiffList.svelte";
  import { DiffLists, setDiffLists, type DiffListName } from "$lib/diffList/diffLists.svelte";
  import { resources as appResources, type ResourceStore } from "$lib/stores/resourceStore";
  import { setNavigator, type Navigator } from "$lib/nav/navigator";
  import { fakeHistory } from "$lib/nav/testSupport";
  import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";

  interface Props {
    resources?: ResourceStore;
    lists?: DiffLists;
    nav?: Navigator;
    list?: DiffListName;
    visible?: () => boolean;
    keys?: readonly ResourceKey[];
    component?: Component;
    children?: Snippet;
  }
  const {
    resources = appResources,
    lists = new DiffLists(),
    nav = fakeHistory().nav,
    list = "diff",
    visible = () => true,
    keys,
    component: Content,
    children,
  }: Props = $props();

  untrack(() => {
    setBackend(createBackend({ resources, log: () => {} }));
    setDiffLists(lists);
    setNavigator(nav);
  });
</script>

<DiffList name={list} visible={visible()} {keys}>
  {#if children}
    {@render children()}
  {:else if Content}
    <Content />
  {/if}
</DiffList>

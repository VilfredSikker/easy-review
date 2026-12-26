<script lang="ts">
  import { untrack, type Component, type Snippet } from "svelte";
  import { createBackend, setBackend } from "$lib/backend/backend";
  import DiffList from "$lib/diffList/DiffList.svelte";
  import { DiffLists, setDiffLists, type DiffListName } from "$lib/diffList/diffLists.svelte";
  import { resources as appResources, type ResourceStore } from "$lib/stores/resourceStore";

  interface Props {
    resources?: ResourceStore;
    lists?: DiffLists;
    list?: DiffListName;
    component?: Component;
    children?: Snippet;
  }
  const { resources = appResources, lists = new DiffLists(), list = "diff", component: Content, children }: Props = $props();

  untrack(() => {
    setBackend(createBackend({ resources, log: () => {} }));
    setDiffLists(lists);
  });
</script>

<DiffList name={list}>
  {#if children}
    {@render children()}
  {:else if Content}
    <Content />
  {/if}
</DiffList>

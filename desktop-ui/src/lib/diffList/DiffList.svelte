<script lang="ts">
  import { onDestroy, untrack, type Snippet } from "svelte";
  import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
  import { getBackend } from "$lib/backend/backend";
  import { setDiffList } from "./diffListState";
  import { getDiffLists, type DiffListName } from "./diffLists.svelte";
  import { ListGate, setListGate } from "./listGate";

  const NO_KEYS: readonly ResourceKey[] = [];

  const {
    name,
    visible = true,
    keys = NO_KEYS,
    children,
  }: { name: DiffListName; visible?: boolean; keys?: readonly ResourceKey[]; children: Snippet } = $props();

  const lists = getDiffLists();
  const listName = untrack(() => name);
  setDiffList(lists.list(listName));
  const gate = setListGate(new ListGate(getBackend().resources, () => visible, () => keys));
  onDestroy(lists.mount(listName, () => visible));
</script>

<div class="contents" data-list={listName} data-keys-held={gate.held}>
  {@render children()}
</div>

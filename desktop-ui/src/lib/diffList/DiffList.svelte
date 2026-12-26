<script lang="ts">
  import { onDestroy, untrack, type Snippet } from "svelte";
  import { getBackend } from "$lib/backend/backend";
  import { setDiffList } from "./diffListState";
  import { getDiffLists, type DiffListName } from "./diffLists.svelte";
  import { ListGate, setListGate } from "./listGate";

  const { name, visible = true, children }: { name: DiffListName; visible?: boolean; children: Snippet } = $props();

  const lists = getDiffLists();
  const listName = untrack(() => name);
  setDiffList(lists.list(listName));
  setListGate(new ListGate(getBackend().resources, () => visible));
  onDestroy(lists.mount(listName, () => visible));
</script>

{@render children()}

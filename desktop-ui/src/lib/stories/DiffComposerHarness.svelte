<script lang="ts">
  import { getDiffList } from "$lib/diffList/diffListState";
  import { untrack } from "svelte";
  import DiffComposer from "$lib/components/DiffComposer.svelte";
  import { pageView } from "$lib/stores/pageView.svelte";
  import type { PageView } from "$lib/pageTypes";

  const { selection: diffSel } = getDiffList();

  interface Props {
    placement: { kind: "flow" } | { kind: "absolute"; topPx: number } | { kind: "sticky" };
    splitPane?: "old" | "new" | null;
    kind?: "comment" | "question" | "note";
    text?: string;
    range?: [number, number];
    snapshot?: PageView;
  }
  const {
    placement,
    splitPane = null,
    kind = "comment",
    text = "",
    range = [36, 39],
    snapshot,
  }: Props = $props();

  $effect(() => {
    if (snapshot) pageView.current = snapshot;
  });

  $effect(() => {
    untrack(() => {
      diffSel.start = range[0];
      diffSel.end = range[1];
      diffSel.file = "src/example/MediaCombobox.svelte";
      diffSel.side = splitPane ?? "new";
      diffSel.kind = kind;
      diffSel.text = text;
      diffSel.dragging = false;
      diffSel.focusPending = false;
    });
  });
</script>

<div
  class="relative h-[420px] overflow-y-auto bg-bg text-fg-2 mono text-[13px]"
  style="border:1px solid var(--color-hairline)"
>
  {#each Array(24) as _, i (i)}
    <div class="h-6 px-4 leading-6 {i === 8 ? 'bg-diff-add-bg' : ''}">
      {i === 8 ? "const selected = true;" : `  // context line ${i}`}
    </div>
  {/each}
  <div class="h-64"></div>

  {#if placement.kind === "flow"}
    <div class="composer-flow-row" style="display:flow-root">
      <DiffComposer {placement} {splitPane} />
    </div>
  {:else}
    <DiffComposer {placement} {splitPane} />
  {/if}
</div>

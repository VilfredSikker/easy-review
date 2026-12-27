import { untrack } from "svelte";
import { resourceClient } from "$lib/protocol/client";
import { latestOnly } from "$lib/arena/liveReads";
import type { ArenaRunSummary } from "$lib/types/arena";
import { JOBS, annotationsKey } from "./annotationsAdapter";
import { ArenaAdapter } from "./arenaAdapter";
import { pageView } from "./pageView.svelte";
import { resources } from "./resourceStore";
import { tabsResource } from "./tabsResource.svelte";

let runs = $state<ArenaRunSummary[]>([]);
/** Bumped by a write that adds or removes a run, so the list is read again. */
let runsWritten = $state(0);

export const arenaAdapter = new ArenaAdapter({
  store: resources,
  client: resourceClient(),
  activeKey: () => tabsResource.activeKey,
  runsMoved: () => {
    runsWritten += 1;
  },
});

const liveRunsMark = $derived(arenaAdapter.runsMark());
const readRuns = latestOnly<ArenaRunSummary[]>();

pageView.overlay((raw) => arenaAdapter.overlay(raw, runs));
$effect.root(() => {
  $effect(() => resources.show(JOBS));
  $effect(() => {
    const key = tabsResource.activeKey;
    untrack(() => {
      runs = [];
    });
    if (key === null) return;
    $effect(() => {
      void liveRunsMark;
      void resources.get(annotationsKey(key))?.version;
      void runsWritten;
      readRuns(
        () => arenaAdapter.runs(),
        (next) => {
          if (tabsResource.activeKey === key) runs = next;
        },
      );
    });
  });
});

export function onJobsMoved(
  handler: () => void,
  adapter: Pick<ArenaAdapter, "jobsVersion"> = arenaAdapter,
): () => void {
  return $effect.root(() => {
    $effect(() => {
      if (adapter.jobsVersion() === null) return;
      untrack(handler);
    });
  });
}

export function followRunProgress(
  onRevision: () => void,
  adapter: Pick<ArenaAdapter, "jobsVersion"> = arenaAdapter,
): () => void {
  return onJobsMoved(onRevision, adapter);
}

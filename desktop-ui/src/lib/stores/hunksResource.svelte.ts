import type { Hunk } from "$lib/protocol/generated/Hunk";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import { resourceClient } from "$lib/protocol/client";
import { HunkLoader, type HashedFile } from "$lib/hunkLoader";
import { profileLogRateLimited } from "$lib/profileLog";
import { diffKey } from "./diffAdapter";
import { HunkSignals, TrackedHunkCache, type Signal } from "./hunkSignals";
import { resources } from "./resourceStore";

class Tick implements Signal {
  private value = $state(0);

  read(): void {
    void this.value;
  }

  bump(): void {
    this.value += 1;
  }
}

const cache = new TrackedHunkCache();
const signals = new HunkSignals(() => new Tick());
const client = resourceClient();

const loader = new HunkLoader({
  cache,
  fetch: (keys) => client.fetch(keys),
  refetchDiff: (tab) => resources.recheck([diffKey(tab)]),
  changed: () => {
    const started = performance.now();
    const hashes = cache.drain();
    const woke = signals.moved(hashes);
    profileLogRateLimited("hunk_batch", {
      ms: Math.round((performance.now() - started) * 100) / 100,
      hashes: hashes.length,
      woke,
      cached: cache.size,
    });
  },
  report: (e) => console.warn(`[hunks] ${e.kind}: ${e.message}`),
});

export const hunksResource = {
  get(hash: string): Hunk[] | undefined {
    signals.read(hash);
    return cache.get(hash);
  },
  load(tab: TabKey, files: readonly HashedFile[]): Promise<void> {
    return loader.load(tab, files);
  },
};

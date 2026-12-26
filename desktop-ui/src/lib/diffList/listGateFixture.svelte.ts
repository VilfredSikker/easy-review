import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { ResourceStore } from "$lib/stores/resourceStore";
import { ListGate } from "./listGate";

export interface GatedList {
  show: (visible: boolean) => void;
  painted: () => readonly string[];
  reads: () => number;
  stop: () => void;
}

function rowsOf(value: unknown): string[] {
  const files = (value as { files?: { path: string }[] } | undefined)?.files ?? [];
  return files.map((file) => file.path);
}

export function gatedList(store: Pick<ResourceStore, "read">, key: ResourceKey): GatedList {
  let visible = $state(true);
  let reads = 0;
  let painted: readonly string[] = [];
  const gate = new ListGate(
    {
      read: (k) => {
        reads += 1;
        return store.read(k);
      },
    },
    () => visible,
  );
  // eslint-disable-next-line er/no-effect -- a test fixture: the root stands in for a mounted list
  const stop = $effect.root(() => {
    const rows = $derived(rowsOf(gate.read(key)?.value));
    // eslint-disable-next-line er/no-effect -- a test fixture: the effect stands in for the list painting its rows
    $effect(() => {
      painted = rows;
    });
  });
  return {
    show: (next) => {
      visible = next;
    },
    painted: () => painted,
    reads: () => reads,
    stop,
  };
}

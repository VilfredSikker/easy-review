import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { ResourceStore } from "./resourceStore";

export interface Readers {
  set: (reader: number, key: ResourceKey | null) => void;
  painted: (reader: number) => number | undefined;
  runs: (reader: number) => number;
  stop: () => void;
}

export function readers(store: Pick<ResourceStore, "read">, initial: readonly (ResourceKey | null)[]): Readers {
  let keys = $state.raw<(ResourceKey | null)[]>([...initial]);
  const painted: (number | undefined)[] = initial.map(() => undefined);
  const runs = initial.map(() => 0);
  const stop = $effect.root(() => {
    initial.forEach((_, reader) => {
      $effect(() => {
        const key = keys[reader];
        runs[reader] += 1;
        painted[reader] = key === null ? undefined : store.read(key)?.version;
      });
    });
  });
  return {
    set: (reader, key) => {
      keys = keys.with(reader, key);
    },
    painted: (reader) => painted[reader],
    runs: (reader) => runs[reader],
    stop,
  };
}

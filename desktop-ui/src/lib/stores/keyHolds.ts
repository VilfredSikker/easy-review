import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import { resourceKeyId } from "./resourceStore";

export interface HoldChange {
  kept: number;
  shown: number;
  released: number;
}

export function holdExactly<T>(
  holds: Map<string, () => void>,
  wanted: Iterable<readonly [string, T]>,
  show: (item: T) => () => void,
): HoldChange {
  const keep = new Map(wanted);
  let released = 0;
  for (const [id, release] of holds) {
    if (keep.has(id)) continue;
    release();
    holds.delete(id);
    released += 1;
  }
  let shown = 0;
  for (const [id, item] of keep) {
    if (holds.has(id)) continue;
    holds.set(id, show(item));
    shown += 1;
  }
  return { kept: keep.size - shown, shown, released };
}

export class KeyHolds {
  private readonly holds = new Map<string, () => void>();

  constructor(private readonly show: (key: ResourceKey) => () => void) {}

  hold(keys: readonly ResourceKey[]): HoldChange {
    return holdExactly(this.holds, keys.map((key) => [resourceKeyId(key), key] as const), this.show);
  }

  releaseAll(): void {
    this.hold([]);
  }
}

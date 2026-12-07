import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import { resourceKeyId } from "./resourceStore";

export interface HoldChange {
  kept: number;
  shown: number;
  released: number;
}

export class KeyHolds {
  private readonly holds = new Map<string, () => void>();

  constructor(private readonly show: (key: ResourceKey) => () => void) {}

  hold(keys: readonly ResourceKey[]): HoldChange {
    const wanted = new Map(keys.map((key) => [resourceKeyId(key), key]));
    let released = 0;
    for (const [id, release] of this.holds) {
      if (wanted.has(id)) continue;
      release();
      this.holds.delete(id);
      released += 1;
    }
    let shown = 0;
    for (const [id, key] of wanted) {
      if (this.holds.has(id)) continue;
      this.holds.set(id, this.show(key));
      shown += 1;
    }
    return { kept: wanted.size - shown, shown, released };
  }

  releaseAll(): void {
    this.hold([]);
  }
}

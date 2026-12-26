import { createSubscriber } from "svelte/reactivity";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { ResourceStore } from "$lib/stores/resourceStore";

export interface ListGateDeps<T> {
  store: Pick<ResourceStore, "show">;
  visible: () => boolean;
  tab: () => TabKey | null;
  keys: (tab: TabKey) => readonly ResourceKey[];
  value: () => T;
}

export class ListGate<T> {
  private holding: { tab: TabKey; track: () => void } | null = null;
  private last: T;
  private count = $state(0);

  constructor(private readonly deps: ListGateDeps<T>, initial: T) {
    this.last = initial;
  }

  get held(): number {
    return this.count;
  }

  get value(): T {
    if (!this.deps.visible()) return this.last;
    const tab = this.deps.tab();
    if (tab !== null) this.hold(tab);
    this.last = this.deps.value();
    return this.last;
  }

  private hold(tab: TabKey): void {
    let holding = this.holding;
    if (holding === null || holding.tab !== tab) {
      const track = createSubscriber(() => {
        const releases = this.deps.keys(tab).map((key) => this.deps.store.show(key));
        this.count += releases.length;
        return () => {
          for (const release of releases) release();
          this.count -= releases.length;
        };
      });
      holding = { tab, track };
      this.holding = holding;
    }
    holding.track();
  }
}

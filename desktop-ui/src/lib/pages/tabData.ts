import { createContext } from "svelte";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { TabRow } from "$lib/protocol/generated/TabRow";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { diffKey } from "$lib/stores/diffAdapter";

const TABS_KEY: ResourceKey = { kind: "tabs" };

export interface TabDataDeps {
  tab: () => TabKey | null;
  resources: {
    get: (key: ResourceKey) => Versioned<Resource> | undefined;
    onAccept: (key: ResourceKey, listener: (entry: Versioned<Resource>) => void) => () => void;
  };
  normaliser: {
    sighted: (row: TabRow, value: Resource) => void;
    retain: (open: ReadonlySet<TabKey>) => void;
  };
}

export const [getTabData, setTabData] = createContext<TabData>();

export class TabData {
  private readonly listening = new Map<TabKey, () => void>();
  private readonly stopTabs: () => void;

  constructor(private readonly deps: TabDataDeps) {
    this.stopTabs = deps.resources.onAccept(TABS_KEY, (entry) => this.follow(entry.value));
    const held = deps.resources.get(TABS_KEY);
    if (held) this.follow(held.value);
  }

  get key(): TabKey | null {
    return this.deps.tab();
  }

  stop(): void {
    this.stopTabs();
    for (const off of this.listening.values()) off();
    this.listening.clear();
  }

  private follow(value: Resource): void {
    if (value.kind !== "tabs") return;
    const open = new Set(value.tabs.map((row) => row.key));
    this.deps.normaliser.retain(open);
    for (const [key, off] of this.listening) {
      if (open.has(key)) continue;
      off();
      this.listening.delete(key);
    }
    for (const row of value.tabs) {
      if (this.listening.has(row.key)) continue;
      const sighted = (diff: Resource) => this.deps.normaliser.sighted(row, diff);
      this.listening.set(row.key, this.deps.resources.onAccept(diffKey(row.key), (entry) => sighted(entry.value)));
      const held = this.deps.resources.get(diffKey(row.key));
      if (held) sighted(held.value);
    }
  }
}

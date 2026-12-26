import { createContext } from "svelte";
import type { Ack } from "$lib/protocol/generated/Ack";
import type { Command } from "$lib/protocol/generated/Command";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { TabRow } from "$lib/protocol/generated/TabRow";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { annotationsKey } from "$lib/stores/annotationsAdapter";
import { diffKey } from "$lib/stores/diffAdapter";

const TABS_KEY: ResourceKey = { kind: "tabs" };

export interface TabDataDeps {
  tab: () => TabKey | null;
  resources: {
    get: (key: ResourceKey) => Versioned<Resource> | undefined;
    load: (key: ResourceKey) => Promise<Resource | undefined>;
    onAccept: (key: ResourceKey, listener: (entry: Versioned<Resource>) => void) => () => void;
    send: (command: Command) => Promise<Ack>;
  };
  onTourPage: (tab: TabKey) => boolean;
  toasts: { error: (message: string) => void };
}

export const [getTabData, setTabData] = createContext<TabData>();

export function normalisedMode(row: TabRow, tourScope: string | null): Command {
  if (tourScope === "pr" && row.pr_number !== null) {
    return { kind: "set_diff_mode", tab: row.key, mode: "pr_diff", prNumber: row.pr_number };
  }
  return { kind: "set_diff_mode", tab: row.key, mode: "branch", prNumber: null };
}

export class TabData {
  private readonly seen = new Set<TabKey>();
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
    for (const [key, off] of this.listening) {
      if (open.has(key)) continue;
      off();
      this.listening.delete(key);
    }
    for (const row of value.tabs) {
      if (this.listening.has(row.key)) continue;
      this.listening.set(
        row.key,
        this.deps.resources.onAccept(diffKey(row.key), (entry) => this.sighted(row, entry.value)),
      );
      const held = this.deps.resources.get(diffKey(row.key));
      if (held) this.sighted(row, held.value);
    }
  }

  private sighted(row: TabRow, value: Resource): void {
    if (value.kind !== "diff" || this.seen.has(row.key)) return;
    this.seen.add(row.key);
    if (value.mode !== "tour" || this.deps.onTourPage(row.key)) return;
    void this.normalise(row);
  }

  private async normalise(row: TabRow): Promise<void> {
    try {
      const annotations = await this.deps.resources.load(annotationsKey(row.key));
      const scope = annotations?.kind === "annotations" ? annotations.tour.scope : null;
      await this.deps.resources.send(normalisedMode(row, scope));
    } catch (e) {
      const text = e && typeof e === "object" && "message" in e ? String(e.message) : String(e);
      this.deps.toasts.error(`The tab's diff source did not change: ${text}`);
    }
  }
}

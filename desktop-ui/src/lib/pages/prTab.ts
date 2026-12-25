import { createContext } from "svelte";
import { createSubscriber } from "svelte/reactivity";
import type { PageView } from "$lib/pageTypes";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import { annotationsKey } from "$lib/stores/annotationsAdapter";
import { diffKey } from "$lib/stores/diffAdapter";
import { reviewedKey } from "$lib/stores/reviewedAdapter";
import type { ResourceStore } from "$lib/stores/resourceStore";

export type PrPage = "tour" | "diff";

export type PrTabState =
  | { kind: "loading" }
  | { kind: "missing" }
  | { kind: "background"; idx: number }
  | { kind: "open"; view: PageView };

type Mode = PageView["mode"];

const TOUR_SOURCES: ReadonlySet<Mode> = new Set<Mode>(["branch", "pr", "tour"]);

export function prPageOf(routeId: string | null): PrPage | null {
  if (routeId === "/pr/[tab]/tour") return "tour";
  if (routeId === "/pr/[tab]/diff") return "diff";
  return null;
}

export function parseTab(param: string | undefined): TabKey | null {
  if (param === undefined || !/^\d+$/.test(param)) return null;
  return Number(param);
}

export function diffSourceOf(view: Pick<PageView, "mode" | "tour">): Mode {
  if (view.mode !== "tour") return view.mode;
  return view.tour?.scope === "pr" ? "pr" : "branch";
}

export function tourDrawable(view: Pick<PageView, "mode">): boolean {
  return TOUR_SOURCES.has(view.mode);
}

export function pageViewFor(view: PageView, page: PrPage): PageView {
  const mode = page === "tour" ? "tour" : diffSourceOf(view);
  return mode === view.mode ? view : { ...view, mode };
}

export class PageVisits {
  private readonly seen = new Set<PrPage>();
  private shown: readonly PrPage[] = [];
  private tab: TabKey | null = null;

  see(tab: TabKey | null, page: PrPage | null): readonly PrPage[] {
    if (tab !== this.tab) {
      this.tab = tab;
      this.seen.clear();
      this.shown = [];
    }
    if (page === null || this.seen.has(page)) return this.shown;
    this.seen.add(page);
    this.shown = [...this.seen];
    return this.shown;
  }
}

export interface PrTabDeps {
  store: Pick<ResourceStore, "show" | "start">;
  tab: () => TabKey | null;
  tabs: () => { loaded: boolean; keys: readonly TabKey[]; activeKey: TabKey | null };
  view: () => PageView | null;
}

export class PrTab {
  private readonly holds = new Map<TabKey, () => void>();
  private readonly live: () => void;

  constructor(private readonly deps: PrTabDeps) {
    this.live = createSubscriber(() => {
      queueMicrotask(() => void deps.store.start());
    });
  }

  get tab(): TabKey | null {
    return this.deps.tab();
  }

  get state(): PrTabState {
    this.live();
    const tab = this.deps.tab();
    const tabs = this.deps.tabs();
    if (!tabs.loaded) return { kind: "loading" };
    const idx = tab === null ? -1 : tabs.keys.indexOf(tab);
    if (tab === null || idx < 0) return { kind: "missing" };
    this.hold(tab);
    if (tabs.activeKey !== tab) return { kind: "background", idx };
    const view = this.deps.view();
    return view === null ? { kind: "loading" } : { kind: "open", view };
  }

  private hold(tab: TabKey): void {
    let subscribe = this.holds.get(tab);
    if (subscribe === undefined) {
      subscribe = createSubscriber(() => {
        const releases = [diffKey(tab), annotationsKey(tab), reviewedKey(tab)].map((key) => this.deps.store.show(key));
        return () => {
          for (const release of releases) release();
        };
      });
      this.holds.set(tab, subscribe);
    }
    subscribe();
  }
}

export const [getPrTab, setPrTab] = createContext<PrTab>();

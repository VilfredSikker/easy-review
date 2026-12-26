import { createContext } from "svelte";
import type { PageView } from "$lib/pageTypes";
import type { TabKey } from "$lib/protocol/generated/TabKey";

export type PrPage = "tour" | "diff";

export const PR_PAGES: readonly PrPage[] = ["tour", "diff"];

export type PrTabState =
  | { kind: "loading" }
  | { kind: "missing" }
  | { kind: "selecting"; idx: number }
  | { kind: "followed"; active: TabKey }
  | { kind: "open"; tab: TabKey };

type Mode = PageView["mode"];

const TOUR_SOURCES: ReadonlySet<Mode> = new Set<Mode>(["branch", "pr", "tour"]);

const PAGE_ROUTES: Readonly<Record<string, PrPage>> = {
  "/spike/pr/[tab]/(review)/tour": "tour",
  "/spike/pr/[tab]/(review)/diff": "diff",
};

export const TAB_ROUTE = "/spike/pr/[tab]";

export function prPageOf(routeId: string | null | undefined): PrPage | null {
  return (routeId && PAGE_ROUTES[routeId]) || null;
}

export function isSpikeRoute(routeId: string | null | undefined): boolean {
  return routeId === TAB_ROUTE || prPageOf(routeId) !== null;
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

export function visitKey(tab: TabKey | null, page: PrPage): string {
  return `${tab ?? "none"}:${page}`;
}

export function keptPages(tab: TabKey | null, visited: ReadonlySet<string>): PrPage[] {
  return PR_PAGES.filter((page) => visited.has(visitKey(tab, page)));
}

export interface TabsView {
  loaded: boolean;
  keys: readonly TabKey[];
  activeKey: TabKey | null;
}

export function prTabState(tab: TabKey | null, tabs: TabsView, synced: TabKey | null): PrTabState {
  if (!tabs.loaded) return { kind: "loading" };
  const idx = tab === null ? -1 : tabs.keys.indexOf(tab);
  if (tab === null || idx < 0) return { kind: "missing" };
  if (tabs.activeKey === tab) return { kind: "open", tab };
  if (synced === tab && tabs.activeKey !== null) return { kind: "followed", active: tabs.activeKey };
  return { kind: "selecting", idx };
}

export interface PrTab {
  readonly tab: TabKey | null;
  readonly state: PrTabState;
  readonly view: PageView | null;
}

export const [getPrTab, setPrTab] = createContext<PrTab>();

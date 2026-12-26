import { createContext } from "svelte";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabRow } from "$lib/protocol/generated/TabRow";
import type { Tabs } from "$lib/protocol/generated/Tabs";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { tabIdentity } from "./tabIdentity";
import {
  href,
  isReviewPage,
  isTabRoute,
  parseRoute,
  reviewPageAvailable,
  type AppRoute,
  type Query,
  type RepoPage,
  type Resolve,
  type ReviewPageName,
  type TabRoute,
} from "./routes";

export interface NavigatorPage {
  readonly route: { readonly id: string | null };
  readonly params: Readonly<Record<string, string | undefined>>;
  readonly url: Query;
}

export interface NavigatorDeps {
  goto: (url: string, options?: { replace?: boolean; reset?: boolean }) => Promise<unknown>;
  page: NavigatorPage;
  preloadCode: (url: string) => Promise<unknown>;
  afterNavigate: (callback: () => void) => void;
  resolve: Resolve;
  tabs?: () => Tabs | null;
  features?: () => { readonly viewTour?: boolean } | null;
}

export interface Navigator {
  readonly current: AppRoute | null;
  go(route: AppRoute, options?: { replace?: boolean; reset?: boolean }): Promise<void>;
  href(route: AppRoute): string;
  leave(): Promise<void>;
  preload(route: AppRoute): Promise<void>;
  afterNavigate(callback: () => void): void;
  record(route: AppRoute, tabIdentity?: string): void;
  lastPage(tabIdentity: string): ReviewPageName;
  lastRepoPage(project: string): RepoPage;
  tabRoute(row: TabRow): TabRoute;
  activeTab(): TabRow | null;
  pageAvailable(page: ReviewPageName): boolean;
}

export const [getNavigator, setNavigator] = createContext<Navigator>();

type Area = "settings" | "inbox" | "repo" | "log" | "export" | "agent-output";

function areaOf(route: AppRoute): Area | null {
  switch (route.to) {
    case "settings":
    case "inbox":
    case "repo":
    case "log":
    case "export":
    case "agent-output":
      return route.to;
    default:
      return null;
  }
}

class AreaMemory {
  private readonly entries: { area: Area; from: AppRoute | null }[] = [];
  private previous: AppRoute | null = null;

  visit(route: AppRoute): void {
    if (route.to === "home") return;
    const area = areaOf(route);
    if (area === null) {
      this.entries.length = 0;
    } else {
      const at = this.entries.findIndex((entry) => entry.area === area);
      if (at < 0) this.entries.push({ area, from: this.previous });
      else this.entries.length = at + 1;
    }
    this.previous = route;
  }

  exitFrom(route: AppRoute): AppRoute | null {
    const area = areaOf(route);
    const from = this.entries.find((entry) => entry.area === area)?.from ?? null;
    if (from && isTabRoute(route) && isTabRoute(from) && from.tab !== route.tab) return null;
    return from;
  }
}

export function heldTabs(resources: { get: (key: ResourceKey) => Versioned<Resource> | undefined }): Tabs | null {
  const held = resources.get({ kind: "tabs" })?.value;
  return held?.kind === "tabs" ? held : null;
}

export function openTabAt(nav: Navigator, tabs: Tabs | null, idx: number): void {
  const row = tabs?.tabs[idx];
  if (!row) return;
  const route = nav.current;
  if (route && isTabRoute(route) && route.tab === row.key) return;
  void nav.go(nav.tabRoute(row));
}

export function createNavigator(deps: NavigatorDeps): Navigator {
  const areas = new AreaMemory();
  const tabPages = new Map<string, ReviewPageName>();
  const repoPages = new Map<string, RepoPage>();
  const current = () => parseRoute({ routeId: deps.page.route.id, params: deps.page.params, url: deps.page.url });
  const pathOf = (route: AppRoute) => href(route, deps.resolve);
  const go = async (route: AppRoute, options: { replace?: boolean; reset?: boolean } = {}) => {
    const kept = options.reset === false ? { reset: false } : {};
    await deps.goto(pathOf(route), { replace: options.replace ?? false, ...kept });
  };
  const lastPage = (identity: string) => tabPages.get(identity) ?? "overview";
  const tabRoute = (row: TabRow): TabRoute => {
    const route = current();
    const kept = route && isTabRoute(route) && !isReviewPage(route.to) ? route.to : null;
    return { to: kept ?? lastPage(tabIdentity(row)), tab: row.key };
  };
  const closed = (route: AppRoute) => {
    const tabs = deps.tabs?.();
    return !!tabs && isTabRoute(route) && !tabs.tabs.some((row) => row.key === route.tab);
  };
  const activeTab = () => {
    const tabs = deps.tabs?.();
    return tabs?.tabs.find((tab) => tab.key === tabs.active) ?? null;
  };
  const fallback = (): AppRoute => {
    const row = activeTab();
    return row ? { to: lastPage(tabIdentity(row)), tab: row.key } : { to: "home" };
  };

  return {
    get current() {
      return current();
    },
    go,
    href: pathOf,
    async leave() {
      const route = current();
      if (!route || areaOf(route) === null) return;
      const from = areas.exitFrom(route);
      await go(from && !closed(from) ? from : fallback());
    },
    async preload(route) {
      await deps.preloadCode(pathOf(route));
    },
    afterNavigate: (callback) => deps.afterNavigate(callback),
    record(route, identity) {
      areas.visit(route);
      if (identity !== undefined && isReviewPage(route.to)) tabPages.set(identity, route.to);
      if (route.to === "repo" && route.page) repoPages.set(route.project, route.page);
    },
    lastPage,
    lastRepoPage: (project) => repoPages.get(project) ?? "overview",
    tabRoute,
    activeTab,
    pageAvailable: (page) => reviewPageAvailable(page, deps.features?.()),
  };
}

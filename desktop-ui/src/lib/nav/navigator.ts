import { createContext } from "svelte";
import {
  href,
  isReviewPage,
  isTabRoute,
  parseRoute,
  type AppRoute,
  type Query,
  type RepoPage,
  type Resolve,
  type ReviewPageName,
} from "./routes";

export interface NavigatorPage {
  readonly route: { readonly id: string | null };
  readonly params: Readonly<Record<string, string | undefined>>;
  readonly url: Query;
}

export interface NavigatorDeps {
  goto: (url: string, options?: { replace?: boolean }) => Promise<unknown>;
  page: NavigatorPage;
  preloadCode: (url: string) => Promise<unknown>;
  afterNavigate: (callback: () => void) => void;
  resolve: Resolve;
}

export interface Navigator {
  readonly current: AppRoute | null;
  go(route: AppRoute, options?: { replace?: boolean }): Promise<void>;
  href(route: AppRoute): string;
  leave(): Promise<void>;
  preload(route: AppRoute): Promise<void>;
  afterNavigate(callback: () => void): void;
  record(route: AppRoute, tabIdentity?: string): void;
  lastPage(tabIdentity: string): ReviewPageName;
  lastRepoPage(project: string): RepoPage;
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

export function createNavigator(deps: NavigatorDeps): Navigator {
  const areas = new AreaMemory();
  const tabPages = new Map<string, ReviewPageName>();
  const repoPages = new Map<string, RepoPage>();
  const current = () => parseRoute({ routeId: deps.page.route.id, params: deps.page.params, url: deps.page.url });
  const pathOf = (route: AppRoute) => href(route, deps.resolve);
  const go = async (route: AppRoute, options: { replace?: boolean } = {}) => {
    await deps.goto(pathOf(route), { replace: options.replace ?? false });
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
      await go(areas.exitFrom(route) ?? { to: "home" });
    },
    async preload(route) {
      await deps.preloadCode(pathOf(route));
    },
    afterNavigate: (callback) => deps.afterNavigate(callback),
    record(route, tabIdentity) {
      areas.visit(route);
      if (tabIdentity !== undefined && isReviewPage(route.to)) tabPages.set(tabIdentity, route.to);
      if (route.to === "repo" && route.page) repoPages.set(route.project, route.page);
    },
    lastPage: (tabIdentity) => tabPages.get(tabIdentity) ?? "overview",
    lastRepoPage: (project) => repoPages.get(project) ?? "overview",
  };
}

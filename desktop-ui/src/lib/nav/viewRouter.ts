import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { MainViewMode } from "$lib/viewMode";
import type { Navigator } from "./navigator";
import { isReviewPage, isTabRoute, replacesEntry, type AppRoute, type ReviewPageName, type TabPage } from "./routes";

export type AreaView = "settings" | "inbox";

export interface ViewRouter {
  open(area: AreaView, section?: string): void;
  leave(): void;
  show(view: MainViewMode, page?: ReviewPageName): Promise<void>;
  page(): ReviewPageName | null;
}

export interface ViewRouterDeps {
  nav: Navigator;
  activeTab: () => TabKey | null;
  pendingSelect: () => TabKey | null;
}

const TAB_VIEWS: Readonly<Record<TabPage, MainViewMode>> = {
  overview: "overview",
  tour: "diff",
  diff: "diff",
  log: "log",
  export: "export-review",
  "agent-output": "agent-output",
};

export function viewOfRoute(route: AppRoute | null): MainViewMode | null {
  if (!route) return null;
  if (isTabRoute(route)) return TAB_VIEWS[route.to];
  if (route.to === "settings" || route.to === "inbox") return route.to;
  return null;
}

export function pageOfView(view: MainViewMode, page: ReviewPageName | undefined): TabPage | null {
  switch (view) {
    case "overview":
      return page ?? "overview";
    case "diff":
      return page ?? "diff";
    case "log":
      return "log";
    case "export-review":
      return "export";
    case "agent-output":
      return "agent-output";
    default:
      return null;
  }
}

export function routeShowsBrowser(route: AppRoute | null): boolean {
  return route !== null && route.to !== "settings" && route.to !== "welcome" && route.to !== "home";
}

export function createViewRouter(deps: ViewRouterDeps): ViewRouter {
  const { nav } = deps;
  return {
    open(area: AreaView, section?: string) {
      const current = nav.current;
      if (area === "inbox") {
        if (current?.to !== "inbox") void nav.go({ to: "inbox" });
        return;
      }
      void nav.go({ to: "settings", ...(section ? { section } : {}) }, { replace: current?.to === "settings" });
    },
    leave() {
      void nav.leave();
    },
    async show(view, page) {
      const to = pageOfView(view, page);
      if (to === null) return;
      const current = nav.current;
      if (current && isTabRoute(current)) {
        const next = { to, tab: current.tab };
        if (deps.pendingSelect() !== null || replacesEntry(current, next)) return;
        await nav.go(next);
        return;
      }
      const tab = deps.activeTab();
      if (tab !== null && (current?.to === "settings" || current?.to === "inbox")) await nav.go({ to, tab });
    },
    page() {
      const current = nav.current;
      return current && isTabRoute(current) && isReviewPage(current.to) ? current.to : null;
    },
  };
}

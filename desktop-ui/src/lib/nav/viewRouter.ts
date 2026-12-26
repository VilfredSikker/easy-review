import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { MainViewMode } from "$lib/viewMode";
import type { Navigator } from "./navigator";
import { isReviewPage, isTabRoute, type AppRoute, type ReviewPageName, type TabPage } from "./routes";

export type AreaView = "settings" | "inbox";

export interface ViewRouter {
  open(area: AreaView, section?: string): void;
  leave(): void;
  show(view: MainViewMode, page?: ReviewPageName): void;
  routed(): MainViewMode | null;
}

export interface ViewRouterDeps {
  nav: Navigator;
  activeTab: () => TabKey | null;
  inTour: () => boolean;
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

export function pageOfView(view: MainViewMode, page: ReviewPageName | undefined, inTour: boolean): TabPage | null {
  switch (view) {
    case "overview":
      return "overview";
    case "diff":
      return page ?? (inTour ? "tour" : "diff");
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
    show(view, page) {
      const to = pageOfView(view, page, deps.inTour());
      if (to === null) return;
      const current = nav.current;
      if (current && isTabRoute(current)) {
        if (deps.pendingSelect() !== null || current.to === to) return;
        void nav.go({ to, tab: current.tab }, { replace: isReviewPage(to) && isReviewPage(current.to) });
        return;
      }
      const tab = deps.activeTab();
      if (tab !== null && (current?.to === "settings" || current?.to === "inbox")) void nav.go({ to, tab });
    },
    routed() {
      const current = nav.current;
      if (!current || !isTabRoute(current) || !isReviewPage(current.to) || current.tab !== deps.activeTab()) return null;
      return viewOfRoute(current);
    },
  };
}

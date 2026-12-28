import type { Navigator } from "./navigator";
import { isReviewPage, isTabRoute, replacesEntry, type AppRoute, type ReviewPageName, type TabPage } from "./routes";

export function shownReviewPage(route: AppRoute | null): ReviewPageName | null {
  return route && isTabRoute(route) && isReviewPage(route.to) ? route.to : null;
}

export function showPage(nav: Navigator, to: TabPage): Promise<void> {
  if (isReviewPage(to) && !nav.pageAvailable(to)) return Promise.resolve();
  const route = nav.current;
  if (route && isTabRoute(route)) {
    const next = { to, tab: route.tab };
    return replacesEntry(route, next) ? Promise.resolve() : nav.go(next);
  }
  if (route?.to !== "settings" && route?.to !== "inbox" && route?.to !== "repo") return Promise.resolve();
  const row = nav.activeTab();
  return row ? nav.go({ to, tab: row.key }) : Promise.resolve();
}

export function openActiveTab(nav: Navigator): Promise<void> {
  const row = nav.activeTab();
  return row ? nav.go(nav.tabRoute(row)) : Promise.resolve();
}

export function openSettings(nav: Navigator, section?: string): Promise<void> {
  const replace = nav.current?.to === "settings";
  return nav.go({ to: "settings", ...(section ? { section } : {}) }, { replace });
}

export function openInbox(nav: Navigator): Promise<void> {
  return nav.current?.to === "inbox" ? Promise.resolve() : nav.go({ to: "inbox" });
}

export function toggleInbox(nav: Navigator): Promise<void> {
  return nav.current?.to === "inbox" ? nav.leave() : nav.go({ to: "inbox" });
}

export function shownRepoProject(route: AppRoute | null): string | null {
  return route?.to === "repo" ? route.project : null;
}

export function openRepoHome(nav: Navigator, project: string): Promise<void> {
  return shownRepoProject(nav.current) === project ? Promise.resolve() : nav.go({ to: "repo", project });
}

export function leaveRepoHome(nav: Navigator): Promise<void> {
  return shownRepoProject(nav.current) === null ? Promise.resolve() : nav.leave();
}

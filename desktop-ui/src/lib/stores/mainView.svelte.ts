import type { SettingsTab } from "../pageTypes";
import type { SettingsSectionId } from "../settingsLink";
import type { MainViewMode } from "../viewMode";
import type { ReviewPageName } from "../nav/routes";
import type { AreaView, ViewRouter } from "../nav/viewRouter";
import { inboxReturnView } from "../inboxNav";

function isAreaView(view: MainViewMode): view is AreaView {
  return view === "settings" || view === "inbox";
}

export class MainView {
  current = $state<MainViewMode>("diff");
  private beforeInbox: MainViewMode | null = null;
  private router: ViewRouter | null = null;

  attach(router: ViewRouter): () => void {
    this.router = router;
    return () => {
      if (this.router === router) this.router = null;
    };
  }

  set(mode: MainViewMode, page?: ReviewPageName): Promise<void> {
    const router = this.router;
    if (router && isAreaView(mode)) {
      router.open(mode);
      return Promise.resolve();
    }
    if (mode === "inbox" && this.current !== "inbox") this.beforeInbox = this.current;
    this.current = mode;
    return router?.show(mode, page) ?? Promise.resolve();
  }

  closeInbox(): void {
    if (this.current !== "inbox") return;
    if (this.router) this.router.leave();
    else this.current = inboxReturnView(this.beforeInbox);
  }

  openSettings(to?: SettingsTab | SettingsSectionId): void {
    if (this.router) this.router.open("settings", to);
    else this.current = "settings";
  }

  page(): ReviewPageName | null {
    return this.router?.page() ?? null;
  }

  followRoute(view: MainViewMode | null): void {
    if (view !== null) this.current = view;
  }
}

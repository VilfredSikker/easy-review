import type { SettingsTab } from "../pageTypes";
import type { SettingsSectionId } from "../settingsLink";
import type { MainViewMode } from "../viewMode";
import type { ReviewPageName } from "../nav/routes";
import type { AreaView, ViewRouter } from "../nav/viewRouter";
import { inboxReturnView } from "../inboxNav";
import { reviewPageIsAvailable } from "./reviewPageAvailability.svelte";
import { ReviewPageMemory, isReviewMainView } from "./reviewPageModel";

function isAreaView(view: MainViewMode): view is AreaView {
  return view === "settings" || view === "inbox";
}

export class MainView {
  current = $state<MainViewMode>("diff");
  private beforeInbox: MainViewMode | null = null;
  private router: ViewRouter | null = null;
  private readonly pages = new ReviewPageMemory();
  private followedTab: string | null = null;

  attach(router: ViewRouter): () => void {
    this.router = router;
    return () => {
      if (this.router === router) this.router = null;
    };
  }

  set(mode: MainViewMode, page?: ReviewPageName): void {
    const router = this.router;
    if (router && isAreaView(mode)) {
      router.open(mode);
      return;
    }
    if (mode === "inbox" && this.current !== "inbox") this.beforeInbox = this.current;
    this.current = mode;
    router?.show(mode, page);
  }

  closeInbox(): void {
    if (this.current !== "inbox") return;
    if (this.router) this.router.leave();
    else this.current = inboxReturnView(this.beforeInbox, reviewPageIsAvailable("overview"));
  }

  openSettings(to?: SettingsTab | SettingsSectionId): void {
    if (this.router) this.router.open("settings", to);
    else this.current = "settings";
  }

  followRoute(view: MainViewMode | null): void {
    if (view === null) return;
    if (!isReviewMainView(view) || !isReviewMainView(this.current)) this.current = view;
  }

  followTab(key: string | null): void {
    const switched = key !== this.followedTab;
    this.followedTab = key;
    const overviewAvailable = reviewPageIsAvailable("overview");
    const remembered = this.pages.follow(key, this.current, overviewAvailable);
    const routed = switched && overviewAvailable && isReviewMainView(this.current) ? this.router?.routed() : null;
    const next = routed ?? remembered;
    if (next && next !== this.current) this.follow(next);
  }

  follow(next: MainViewMode): void {
    this.current = next;
    this.router?.show(next);
  }
}

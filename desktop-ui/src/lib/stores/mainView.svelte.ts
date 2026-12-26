import type { SettingsTab } from "../pageTypes";
import type { SettingsSectionId } from "../settingsLink";
import type { MainViewMode } from "../viewMode";
import type { ReviewPageName } from "../nav/routes";
import type { AreaView, ViewRouter } from "../nav/viewRouter";
import { inboxReturnView } from "../inboxNav";
import { reviewPageIsAvailable } from "./reviewPageAvailability.svelte";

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

  openRepo(project: string): void {
    this.router?.openRepo(project);
  }

  leaveRepo(): void {
    if (this.router?.repoProject() != null) this.router.leave();
  }

  get repoProject(): string | null {
    return this.router?.repoProject() ?? null;
  }

  followRoute(view: MainViewMode | null): void {
    if (view === null) return;
    if (isAreaView(view) || isAreaView(this.current)) this.current = view;
  }

  follow(next: MainViewMode): void {
    this.current = next;
    this.router?.show(next);
  }
}

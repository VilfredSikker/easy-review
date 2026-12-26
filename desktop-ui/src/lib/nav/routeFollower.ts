import type { Ack } from "$lib/protocol/generated/Ack";
import type { Command } from "$lib/protocol/generated/Command";
import type { Project } from "$lib/protocol/generated/Project";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { TabRow } from "$lib/protocol/generated/TabRow";
import type { Tabs } from "$lib/protocol/generated/Tabs";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { shownPage } from "$lib/repoHomeModel";
import type { Navigator } from "./navigator";
import { isTabRoute, type AppRoute, type RepoRoute, type TabRoute } from "./routes";

export interface FollowerDeps {
  nav: Navigator;
  resources: { load: (key: ResourceKey) => Promise<Resource | undefined> };
  send: (command: Command) => Promise<Ack>;
  toasts: { error: (message: string) => void };
  served: (route: AppRoute) => boolean;
}

export function tabIdentity(row: TabRow): string {
  const kind = row.kind === "local_pr" ? "local_branch" : row.kind;
  return `${row.repo_root}|${kind}|${row.pr_number ?? row.branch ?? ""}`;
}

function tabsVersion(ack: Ack): number {
  return ack.changed.find((change) => change.key.kind === "tabs")?.version ?? 0;
}

function message(e: unknown): string {
  if (e && typeof e === "object" && "message" in e) return String(e.message);
  return String(e);
}

export class RouteFollower {
  private turn = 0;
  private enteredProject: string | null = null;
  private pending: TabKey | null = null;
  private selectedAt: number | null = null;
  private held: Versioned<Resource> | null = null;
  private newest: Versioned<Resource> | null = null;
  private navigating = 0;

  constructor(private readonly deps: FollowerDeps) {
    deps.nav.afterNavigate(() => void this.navigated());
  }

  get pendingSelect(): TabKey | null {
    return this.pending;
  }

  async navigated(): Promise<void> {
    const turn = ++this.turn;
    const route = this.deps.nav.current;
    if (!route) return;
    if (route.to !== "repo") this.enteredProject = null;
    this.navigating += 1;
    try {
      if (isTabRoute(route)) await this.onTab(route, turn);
      else if (route.to === "repo") await this.onRepo(route, turn);
      else if (route.to === "home") await this.fromHome(turn);
      else if (route.to === "welcome") await this.fromWelcome(route, turn);
      else this.deps.nav.record(route);
    } finally {
      this.navigating -= 1;
    }
    this.release();
  }

  accepted(entry: Versioned<Resource>): void {
    if (entry.value.kind !== "tabs") return;
    if (this.newest === null || entry.version >= this.newest.version) this.newest = entry;
    const tabs = entry.value;
    if (this.pending !== null) {
      const open = tabs.tabs.some((tab) => tab.key === this.pending);
      if (open && (this.selectedAt === null || entry.version < this.selectedAt)) return;
      this.pending = null;
      this.selectedAt = null;
    }
    if (this.navigating > 0) {
      this.held = entry;
      return;
    }
    this.held = null;
    const route = this.deps.nav.current;
    if (!route) return;
    const row = tabs.tabs.find((tab) => tab.key === tabs.active);
    if (route.to === "welcome") {
      if (row) void this.redirect({ to: this.deps.nav.lastPage(tabIdentity(row)), tab: row.key });
      return;
    }
    if (!isTabRoute(route) || route.tab === tabs.active) return;
    void this.redirect(row ? { to: route.to, tab: row.key } : { to: "welcome" });
  }

  private release(): void {
    if (this.navigating > 0 || this.held === null) return;
    const entry = this.held;
    this.held = null;
    this.accepted(entry);
  }

  private catchUp(version: number): void {
    const seen = this.newest;
    if (seen !== null && seen.version >= version) this.accepted(seen);
  }

  private async tabs(): Promise<Tabs | null> {
    const held = await this.deps.resources.load({ kind: "tabs" });
    return held?.kind === "tabs" ? held : null;
  }

  private async projects(): Promise<Project[] | null> {
    const held = await this.deps.resources.load({ kind: "projects" });
    return held?.kind === "projects" ? held.projects : null;
  }

  private async onTab(route: TabRoute, turn: number): Promise<void> {
    const tabs = await this.tabs();
    if (turn !== this.turn) return;
    if (!tabs) {
      this.deps.nav.record(route);
      return;
    }
    const row = tabs.tabs.find((tab) => tab.key === route.tab);
    if (!row) {
      await this.gone("That tab is closed");
      return;
    }
    this.deps.nav.record(route, tabIdentity(row));
    if (tabs.active !== route.tab) await this.select(route.tab);
  }

  private async select(tab: TabKey): Promise<void> {
    this.pending = tab;
    this.selectedAt = null;
    this.held = null;
    this.newest = null;
    try {
      const ack = await this.deps.send({ kind: "select_tab", key: tab });
      if (this.pending !== tab) return;
      this.selectedAt = tabsVersion(ack);
      this.catchUp(this.selectedAt);
    } catch (e) {
      if (this.pending !== tab) return;
      this.pending = null;
      this.selectedAt = null;
      this.deps.toasts.error(`The tab did not open: ${message(e)}`);
      await this.redirect({ to: "home" });
    }
  }

  private async onRepo(route: RepoRoute, turn: number): Promise<void> {
    const projects = await this.projects();
    if (turn !== this.turn) return;
    const project = projects?.find((p) => p.id === route.project);
    if (projects && !project) {
      await this.gone("That project was removed");
      return;
    }
    if (project) this.enter(project);
    const wanted = route.page ?? this.deps.nav.lastRepoPage(route.project);
    const page = project ? shownPage(wanted, project) : wanted;
    if (page === route.page) this.deps.nav.record(route);
    else await this.redirect({ ...route, page });
  }

  private enter(project: Project): void {
    if (this.enteredProject === project.id) return;
    this.enteredProject = project.id;
    if (project.remoteOnly) return;
    this.deps
      .send({ kind: "check_repo_setup", root: project.rootPath, fresh: false })
      .catch((e: unknown) => this.deps.toasts.error(`Repo setup: ${message(e)}`));
  }

  private async fromHome(turn: number): Promise<void> {
    const tabs = await this.tabs();
    if (turn !== this.turn || !tabs) return;
    const row = tabs.tabs.find((tab) => tab.key === tabs.active);
    if (!row) {
      await this.redirect({ to: "welcome" });
      return;
    }
    await this.redirect({ to: this.deps.nav.lastPage(tabIdentity(row)), tab: row.key });
  }

  private async fromWelcome(route: AppRoute, turn: number): Promise<void> {
    this.deps.nav.record(route);
    const tabs = await this.tabs();
    if (turn !== this.turn || !tabs) return;
    const row = tabs.tabs.find((tab) => tab.key === tabs.active);
    if (row) await this.redirect({ to: this.deps.nav.lastPage(tabIdentity(row)), tab: row.key });
  }

  private async gone(toast: string): Promise<void> {
    this.deps.toasts.error(toast);
    await this.redirect({ to: "home" });
  }

  private async redirect(route: AppRoute): Promise<void> {
    if (this.deps.served(route)) await this.deps.nav.go(route, { replace: true });
  }
}

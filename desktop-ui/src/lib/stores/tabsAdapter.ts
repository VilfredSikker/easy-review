import type { BrowserLayout } from "$lib/protocol/generated/BrowserLayout";
import type { Command } from "$lib/protocol/generated/Command";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { TabKind } from "$lib/protocol/generated/TabKind";
import type { TabRow } from "$lib/protocol/generated/TabRow";
import type { Tabs } from "$lib/protocol/generated/Tabs";
import type { TabSummary } from "$lib/pageTypes";
import type { ResourceStore } from "./resourceStore";

export const TABS_KEY: ResourceKey = { kind: "tabs" };

export interface TabsView {
  tabs: TabSummary[];
  active: number;
}

/** The snapshot names a local PR tab by the branch view it opens. */
function summaryKind(kind: TabKind): TabSummary["kind"] {
  return kind === "local_pr" ? "local_branch" : kind;
}

export type TabStaleness = (row: TabRow, isActive: boolean) => boolean;

export function tabsFromResource(wire: Tabs, stale: TabStaleness = () => false): TabsView {
  const at = wire.active === null ? -1 : wire.tabs.findIndex((row) => row.key === wire.active);
  const active = Math.max(at, 0);
  const tabs = wire.tabs.map(
    (row: TabRow, idx): TabSummary => ({
      idx,
      label: row.label,
      kind: summaryKind(row.kind),
      branch: row.branch,
      pr_number: row.pr_number,
      remote: row.remote,
      repo_root: row.repo_root,
      is_active: idx === active,
      change_token: row.change_token,
      live_branch: row.live_branch,
      stale: stale(row, idx === active),
    }),
  );
  return { tabs, active: tabs[active]?.idx ?? 0 };
}

type Args = Record<string, unknown>;

/**
 * The wire command for a tab command or an open `app.cmd` was asked for,
 * from the arguments its callers pass; undefined for any other command, null
 * for a prefetch with no hint to pin. A position names the tab `keyAt` gives
 * for it, as the strip rendered it.
 */
export function wireCommand(
  command: string,
  a: Args,
  keyAt: (idx: number) => TabKey | null,
): Command | null | undefined {
  return tabCommand(command, a, keyAt) ?? openCommand(command, a);
}

function tabCommand(command: string, a: Args, keyAt: (idx: number) => TabKey | null): Command | undefined {
  const key = (idx: unknown): TabKey => {
    const at = typeof idx === "number" ? keyAt(idx) : null;
    if (at === null) throw new Error(`${command}: no tab at position ${String(idx)}`);
    return at;
  };
  const painted = (tab: unknown): TabKey => {
    if (typeof tab !== "number") throw new Error(`${command}: no tab painted`);
    return tab;
  };
  switch (command) {
    case "new_tab":
      return { kind: "new_tab" };
    case "select_tab":
      return { kind: "select_tab", key: key(a.idx) };
    case "close_tab":
      return { kind: "close_tab", key: key(a.idx) };
    case "reorder_tabs":
      return { kind: "reorder_tabs", key: key(a.fromIdx), toIdx: Number(a.toIdx) };
    case "update_tab_browser":
      return {
        kind: "update_tab_browser",
        tab: painted(a.tab),
        layout: (a.layout as BrowserLayout | undefined) ?? null,
        url: (a.url as string | undefined) ?? null,
        navigate: a.navigate === true,
        annotate: (a.annotate as boolean | undefined) ?? null,
        tooltips: (a.tooltips as boolean | undefined) ?? null,
        splitRatio: (a.splitRatio as number | undefined) ?? null,
      };
    case "cycle_tab_browser_layout":
      return { kind: "cycle_tab_browser_layout", tab: painted(a.tab) };
    case "browser_navigate":
      return { kind: "browser_navigate", tab: painted(a.tab), input: String(a.input ?? "") };
    case "browser_back":
      return { kind: "browser_back", tab: painted(a.tab) };
    case "browser_forward":
      return { kind: "browser_forward", tab: painted(a.tab) };
    case "browser_stop":
      return { kind: "browser_stop", tab: painted(a.tab) };
    case "browser_reload":
      return { kind: "browser_reload", tab: painted(a.tab) };
    default:
      return undefined;
  }
}

function openCommand(command: string, a: Args): Command | null | undefined {
  const replace = a.replace === true;
  switch (command) {
    // A PR branch opens as the PR's review, as the service's open does.
    case "open_pr_review":
    case "open_pr_branch":
      return { kind: "open_pr_review", projectId: String(a.projectId), prNumber: Number(a.prNumber), replace };
    case "open_remote_pr":
      return { kind: "open_remote_pr", owner: String(a.owner), repo: String(a.repo), number: Number(a.number), replace };
    case "open_pr_url":
      return { kind: "open_pr_url", url: String(a.url), replace };
    case "open_local_branch":
      return { kind: "open_local_branch", projectId: String(a.projectId), name: String(a.name), replace };
    case "open_project_branch":
      return { kind: "open_project_branch", projectId: String(a.projectId), branch: String(a.branch), replace };
    case "open_worktree":
      return { kind: "open_worktree" };
    case "set_active_project":
      return { kind: "set_active_project", projectId: String(a.id) };
    // The page asks for a new tab; the wire asks whether to replace the active one.
    case "open_inbox_item":
      return { kind: "open_inbox_item", id: String(a.id), replace: a.newTab !== true };
    case "prefetch_inbox_item":
      return { kind: "prefetch_inbox_item", id: String(a.id) };
    case "prefetch_pr_open":
      return prefetchCommand(a);
    case "prefetch_remote_pr_open":
      return { kind: "prefetch_remote_pr_open", owner: String(a.owner), repo: String(a.repo), number: Number(a.number) };
    default:
      return undefined;
  }
}

function prefetchCommand(a: Args): Command | null {
  const hint = a.hint as { baseRef: string; headRef: string; headOid: string; updatedAt: string } | undefined;
  if (!hint) return null;
  const { baseRef, headRef, headOid, updatedAt } = hint;
  return {
    kind: "prefetch_pr_open",
    projectId: String(a.projectId),
    prNumber: Number(a.prNumber),
    hint: { baseRef, headRef, headOid, updatedAt },
  };
}

interface TabsAdapterDeps {
  store: Pick<ResourceStore, "get" | "show" | "send" | "whenAt">;
  stale?: TabStaleness;
}

export class TabsAdapter {
  constructor(private readonly deps: TabsAdapterDeps) {
    deps.store.show(TABS_KEY);
  }

  read(): TabsView {
    const held = this.held();
    if (held === null) return { tabs: [], active: 0 };
    return tabsFromResource(held, this.deps.stale);
  }

  get loaded(): boolean {
    return this.held() !== null;
  }

  prRows(): { key: TabKey; remote: string }[] {
    return (this.held()?.tabs ?? []).flatMap((row) =>
      row.pr_number !== null && row.remote ? [{ key: row.key, remote: row.remote }] : [],
    );
  }

  get keys(): TabKey[] {
    return (this.held()?.tabs ?? []).map((row) => row.key);
  }

  get tabs(): TabSummary[] {
    return this.read().tabs;
  }

  get active(): number {
    return this.read().active;
  }

  get activeTab(): TabSummary | null {
    const view = this.read();
    return view.tabs.find((tab) => tab.is_active) ?? view.tabs[view.active] ?? null;
  }

  get activeKey(): TabKey | null {
    return this.held()?.active ?? null;
  }

  keyAt(idx: number): TabKey | null {
    return this.held()?.tabs[idx]?.key ?? null;
  }

  rowAt(idx: number): TabRow | null {
    return this.held()?.tabs[idx] ?? null;
  }

  route(command: string, args: Args = {}): Promise<void> | null {
    let wire: Command | null | undefined;
    try {
      wire = wireCommand(command, args, (idx) => this.keyAt(idx));
    } catch (e) {
      return Promise.reject(e);
    }
    if (wire === undefined) return null;
    return wire === null ? Promise.resolve() : this.send(wire);
  }

  private async send(command: Command): Promise<void> {
    let ack;
    try {
      ack = await this.deps.store.send(command);
    } catch (e) {
      throw new Error((e as { message?: string }).message ?? String(e), { cause: e });
    }
    await Promise.all(ack.changed.map(({ key, version }) => this.deps.store.whenAt(key, version)));
  }

  private held(): Tabs | null {
    const held = this.deps.store.get(TABS_KEY)?.value;
    return held?.kind === "tabs" ? held : null;
  }
}

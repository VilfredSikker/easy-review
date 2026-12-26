import { describe, expect, it } from "bun:test";
import type { Ack } from "$lib/protocol/generated/Ack";
import type { Command } from "$lib/protocol/generated/Command";
import type { Project } from "$lib/protocol/generated/Project";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabRow } from "$lib/protocol/generated/TabRow";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { tabIdentity } from "./tabIdentity";
import { RouteFollower } from "./routeFollower";
import type { AppRoute } from "./routes";
import { fakeHistory } from "./testSupport";

const row = (key: number, over: Partial<TabRow> = {}): TabRow => ({
  key,
  kind: "local_pr",
  label: `ledger ${key}`,
  repo_root: "/home/dev/ledger",
  branch: "feature/invoices",
  pr_number: 40 + key,
  remote: "northwind/ledger",
  live_branch: null,
  change_token: "t",
  ...over,
});

const project = (id: string, over: Partial<Project> = {}): Project => ({
  id,
  name: id,
  rootPath: `/home/dev/${id}`,
  remote: null,
  remoteOnly: false,
  autoTriageMaxDiffKb: 100,
  reviewIgnoreGlobs: [],
  ...over,
});

const ledger = project("ledger", { remote: "northwind/ledger" });

const push = (tabs: TabRow[], active: number | null, version = 10): Versioned<Resource> => ({
  key: { kind: "tabs" },
  version,
  value: { kind: "tabs", tabs, active },
});

interface Setup {
  tabs?: TabRow[];
  active?: number | null;
  projects?: Project[];
  refuse?: boolean;
  hold?: boolean;
  selectVersion?: number | null;
}

function start({
  tabs = [row(1), row(2)],
  active = 1,
  projects = [],
  refuse = false,
  hold = false,
  selectVersion = 5,
}: Setup = {}) {
  const h = fakeHistory();
  const sent: Command[] = [];
  let release = () => {};
  const toasts: string[] = [];
  const load = async (key: ResourceKey): Promise<Resource | undefined> => {
    if (key.kind === "tabs") return { kind: "tabs", tabs, active };
    if (key.kind === "projects") return { kind: "projects", projects } as Resource;
    return undefined;
  };
  const follower = new RouteFollower({
    nav: h.nav,
    resources: { load },
    send: async (command): Promise<Ack> => {
      sent.push(command);
      if (hold) await new Promise<void>((done) => (release = done));
      if (refuse) throw new Error("no such tab");
      const changed =
        command.kind === "select_tab" && selectVersion !== null
          ? [{ key: { kind: "tabs" } as const, version: selectVersion }]
          : [];
      return { changed, created: null };
    },
    toasts: { error: (text) => toasts.push(text) },
  });
  const settle = () => new Promise((done) => setTimeout(done, 0));
  const show = async (route: AppRoute) => {
    h.expecting(route);
    h.show(route);
    await settle();
  };
  const resolveSend = async () => {
    release();
    await settle();
  };
  return { h, follower, sent, toasts, show, settle, resolveSend };
}

describe("RouteFollower", () => {
  it("replaces / with the active tab's last page, the Overview on a first visit", async () => {
    const { h, show } = start({ active: 2 });
    h.expecting({ to: "overview", tab: 2 });
    await show({ to: "home" });
    expect(h.gone).toEqual([{ url: "/pr/2/overview", replace: true }]);
  });

  it("returns to the page the tab's identity was left on", async () => {
    const { h, show } = start();
    await show({ to: "diff", tab: 1 });
    expect(h.nav.lastPage(tabIdentity(row(1)))).toBe("diff");
    await show({ to: "home" });
    expect(h.gone.at(-1)).toEqual({ url: "/pr/1/diff", replace: true });
  });

  it("replaces / with /welcome when there is no active tab", async () => {
    const { h, show } = start({ tabs: [], active: null });
    await show({ to: "home" });
    expect(h.gone).toEqual([{ url: "/welcome", replace: true }]);
  });

  it("toasts and redirects a URL naming a closed tab", async () => {
    const { h, toasts, sent, show } = start();
    await show({ to: "log", tab: 99 });
    expect(toasts).toEqual(["That tab is closed"]);
    expect(h.gone).toEqual([{ url: "/", replace: true }]);
    expect(sent).toEqual([]);
  });

  it("mirrors the URL's tab with select_tab only when it is not active", async () => {
    const { follower, sent, show } = start({ active: 1 });
    await show({ to: "diff", tab: 1 });
    expect(sent).toEqual([]);
    await show({ to: "diff", tab: 2 });
    expect(sent).toEqual([{ kind: "select_tab", key: 2 }]);
    expect(follower.pendingSelect).toBe(2);
  });

  it("toasts and goes home when select_tab is refused", async () => {
    const { h, follower, toasts, show } = start({ refuse: true });
    await show({ to: "diff", tab: 2 });
    expect(toasts).toEqual(["The tab did not open: no such tab"]);
    expect(follower.pendingSelect).toBeNull();
    expect(h.gone).toEqual([{ url: "/", replace: true }]);
  });

  it("toasts and redirects a removed project", async () => {
    const { h, toasts, show } = start();
    await show({ to: "repo", project: "gone", page: "setup" });
    expect(toasts).toEqual(["That project was removed"]);
    expect(h.gone).toEqual([{ url: "/", replace: true }]);
  });

  it("checks repo setup on entering a project, not on page switches or remote-only projects", async () => {
    const { sent, show } = start({ projects: [ledger, project("remote", { remoteOnly: true })] });
    await show({ to: "repo", project: "ledger", page: "overview" });
    await show({ to: "repo", project: "ledger", page: "setup" });
    await show({ to: "repo", project: "remote", page: "setup" });
    await show({ to: "inbox" });
    await show({ to: "repo", project: "ledger", page: "setup" });
    expect(sent).toEqual([
      { kind: "check_repo_setup", root: "/home/dev/ledger", fresh: false },
      { kind: "check_repo_setup", root: "/home/dev/ledger", fresh: false },
    ]);
  });

  it("replaces a bare project URL with its last repo page", async () => {
    const { h, show } = start({ projects: [ledger] });
    await show({ to: "repo", project: "ledger", page: "activity" });
    await show({ to: "repo", project: "ledger" });
    expect(h.gone.at(-1)).toEqual({ url: "/repo/ledger/activity", replace: true });
  });

  it("lands a reopened project on the page it was left on", async () => {
    const { h, show } = start({ projects: [ledger] });
    await show({ to: "repo", project: "ledger", page: "overview" });
    await show({ to: "repo", project: "ledger", page: "memory" });
    await show({ to: "inbox" });
    await show({ to: "repo", project: "ledger" });
    expect(h.gone.at(-1)).toEqual({ url: "/repo/ledger/memory", replace: true });
  });

  it("opens a project the first time on its Overview", async () => {
    const { h, show } = start({ projects: [ledger] });
    await show({ to: "repo", project: "ledger" });
    expect(h.gone).toEqual([{ url: "/repo/ledger/overview", replace: true }]);
  });

  it("replaces a page a project without a remote does not offer with its first page", async () => {
    const { h, show } = start({ projects: [project("scratch")] });
    await show({ to: "repo", project: "scratch" });
    expect(h.gone).toEqual([{ url: "/repo/scratch/architecture", replace: true }]);
    await show({ to: "repo", project: "scratch", page: "memory" });
    expect(h.gone.at(-1)).toEqual({ url: "/repo/scratch/architecture", replace: true });
  });

  it("checks repo setup once per entry, across page switches and redirects", async () => {
    const { sent, show } = start({ projects: [ledger] });
    await show({ to: "repo", project: "ledger" });
    await show({ to: "repo", project: "ledger", page: "overview" });
    await show({ to: "repo", project: "ledger", page: "architecture" });
    expect(sent.filter((command) => command.kind === "check_repo_setup")).toHaveLength(1);
  });

  it("drops a validation that a later navigation overtook", async () => {
    const { h, toasts, settle } = start();
    h.show({ to: "log", tab: 99 });
    h.show({ to: "inbox" });
    await settle();
    expect(toasts).toEqual([]);
    expect(h.gone).toEqual([]);
  });

  it("pushes to the service's active tab on its last review page when the shown tab stays open", async () => {
    const { h, follower, show } = start();
    await show({ to: "diff", tab: 2 });
    await show({ to: "diff", tab: 1 });
    follower.accepted(push([row(1), row(2)], 2, 20));
    await Promise.resolve();
    expect(h.gone.at(-1)).toEqual({ url: "/pr/2/diff", replace: false });
  });

  it("pushes to the new tab's Overview on a first visit", async () => {
    const { h, follower, show } = start({ tabs: [row(1), row(2), row(3)] });
    await show({ to: "diff", tab: 1 });
    follower.accepted(push([row(1), row(2), row(3)], 3, 20));
    await Promise.resolve();
    expect(h.gone.at(-1)).toEqual({ url: "/pr/3/overview", replace: false });
  });

  it("keeps the Log, Export and Agent output page across a tab switch", async () => {
    const { h, follower, show } = start();
    await show({ to: "log", tab: 1 });
    follower.accepted(push([row(1), row(2)], 2, 20));
    await Promise.resolve();
    expect(h.gone.at(-1)).toEqual({ url: "/pr/2/log", replace: false });
  });

  it("replaces a closed shown tab with the new active tab's page, with no toast", async () => {
    const { h, follower, toasts, show } = start();
    await show({ to: "diff", tab: 2 });
    await show({ to: "overview", tab: 1 });
    follower.accepted(push([row(2)], 2, 20));
    await Promise.resolve();
    expect(h.gone.at(-1)).toEqual({ url: "/pr/2/diff", replace: true });
    expect(toasts).toEqual([]);
  });

  it("replaces a tab the service replaced with the new key on the same page", async () => {
    const { h, follower, toasts, show } = start();
    await show({ to: "diff", tab: 1 });
    follower.accepted(push([row(7, { pr_number: 41 }), row(2)], 7, 20));
    await Promise.resolve();
    expect(h.gone.at(-1)).toEqual({ url: "/pr/7/diff", replace: true });
    expect(toasts).toEqual([]);
  });

  it("keeps the reader where they went when a refused select lands after they moved on", async () => {
    const { h, follower, toasts, show, resolveSend } = start({ hold: true, refuse: true });
    await show({ to: "diff", tab: 2 });
    await show({ to: "settings" });
    const before = h.gone.length;
    await resolveSend();
    expect(follower.pendingSelect).toBeNull();
    expect(toasts).toEqual(["The tab did not open: no such tab"]);
    expect(h.gone.length).toBe(before);
  });

  it("ignores pushes for another tab until its own select resolves", async () => {
    const { h, follower, show, resolveSend } = start({ hold: true });
    await show({ to: "diff", tab: 2 });
    const before = h.gone.length;
    follower.accepted(push([row(1), row(2)], 1, 4));
    expect(follower.pendingSelect).toBe(2);
    expect(h.gone.length).toBe(before);
    await resolveSend();
    follower.accepted(push([row(1), row(2)], 2));
    expect(follower.pendingSelect).toBeNull();
    expect(h.gone.length).toBe(before);
    follower.accepted(push([row(1), row(2)], 1));
    await Promise.resolve();
    expect(h.gone.at(-1)).toEqual({ url: "/pr/1/overview", replace: false });
  });

  it("keeps a page switch made while its tab's select is pending, and records the new page", async () => {
    const { h, follower, sent, show, resolveSend } = start({ hold: true });
    await show({ to: "diff", tab: 2 });
    expect(follower.pendingSelect).toBe(2);
    await show({ to: "overview", tab: 2 });
    const before = h.gone.length;
    follower.accepted(push([row(1), row(2)], 1, 4));
    await Promise.resolve();
    expect(h.gone.length).toBe(before);
    await resolveSend();
    follower.accepted(push([row(1), row(2)], 2));
    await Promise.resolve();
    expect(follower.pendingSelect).toBeNull();
    expect(h.gone.length).toBe(before);
    expect(sent.every((command) => command.kind === "select_tab" && command.key === 2)).toBe(true);
    expect(h.nav.lastPage(tabIdentity(row(2)))).toBe("overview");
  });

  it("follows the first push after select resolves even when the service has moved on", async () => {
    const { h, follower, show } = start({ tabs: [row(1), row(2), row(3)] });
    h.expecting({ to: "diff", tab: 3 });
    await show({ to: "diff", tab: 2 });
    expect(follower.pendingSelect).toBe(2);
    follower.accepted(push([row(1), row(2), row(3)], 3));
    expect(follower.pendingSelect).toBeNull();
    await Promise.resolve();
    expect(h.gone.at(-1)).toEqual({ url: "/pr/3/overview", replace: false });
  });

  it("ignores an older push that lands after select resolves", async () => {
    const { h, follower, show, resolveSend } = start({ hold: true, selectVersion: 7 });
    await show({ to: "diff", tab: 2 });
    const before = h.gone.length;
    await resolveSend();
    follower.accepted(push([row(1), row(2)], 1, 6));
    await Promise.resolve();
    expect(follower.pendingSelect).toBe(2);
    expect(h.gone.length).toBe(before);
    follower.accepted(push([row(1), row(2)], 2, 7));
    expect(follower.pendingSelect).toBeNull();
    expect(h.gone.length).toBe(before);
  });

  it("clears the pending select when its version landed before select resolved", async () => {
    const { h, follower, show, resolveSend } = start({ hold: true, selectVersion: 7 });
    await show({ to: "diff", tab: 2 });
    const before = h.gone.length;
    follower.accepted(push([row(1), row(2)], 2, 7));
    expect(follower.pendingSelect).toBe(2);
    await resolveSend();
    expect(follower.pendingSelect).toBeNull();
    expect(h.gone.length).toBe(before);
    follower.accepted(push([row(1), row(2)], 1, 8));
    await Promise.resolve();
    expect(h.gone.at(-1)).toEqual({ url: "/pr/1/overview", replace: false });
  });

  it("keeps waiting when only an older version landed before select resolved", async () => {
    const { h, follower, show, resolveSend } = start({ hold: true, selectVersion: 7 });
    await show({ to: "diff", tab: 2 });
    const before = h.gone.length;
    follower.accepted(push([row(1), row(2)], 1, 6));
    await resolveSend();
    expect(follower.pendingSelect).toBe(2);
    expect(h.gone.length).toBe(before);
  });

  it("takes any push as the select's when its Ack names no tabs version", async () => {
    const { h, follower, show, resolveSend } = start({ hold: true, selectVersion: null });
    await show({ to: "diff", tab: 2 });
    const before = h.gone.length;
    await resolveSend();
    expect(follower.pendingSelect).toBe(2);
    follower.accepted(push([row(1), row(2)], 2, 0));
    expect(follower.pendingSelect).toBeNull();
    expect(h.gone.length).toBe(before);
  });

  it("stops waiting for a pending tab that was closed", async () => {
    const { h, follower, show, resolveSend } = start({ hold: true });
    await show({ to: "diff", tab: 2 });
    follower.accepted(push([row(1)], 1));
    expect(follower.pendingSelect).toBeNull();
    await resolveSend();
    expect(h.gone.at(-1)).toEqual({ url: "/pr/1/overview", replace: true });
  });

  it("applies a push that arrived while a navigation was settling", async () => {
    const { h, follower, settle } = start();
    h.expecting({ to: "diff", tab: 2 });
    h.show({ to: "diff", tab: 1 });
    follower.accepted(push([row(1), row(2)], 2));
    expect(h.gone).toEqual([]);
    await settle();
    expect(h.gone.at(-1)).toEqual({ url: "/pr/2/overview", replace: false });
  });

  it("goes to /welcome once the last tab is gone", async () => {
    const { h, follower, show } = start();
    await show({ to: "overview", tab: 1 });
    follower.accepted(push([], null));
    await Promise.resolve();
    expect(h.gone.at(-1)).toEqual({ url: "/welcome", replace: true });
  });

  it("leaves Settings open when the active tab changes", async () => {
    const { h, follower, show } = start();
    await show({ to: "settings", section: "review" });
    follower.accepted(push([row(1), row(2)], 2));
    await Promise.resolve();
    expect(h.gone).toEqual([]);
  });

  it("leaves /welcome for the first tab that opens", async () => {
    const { h, follower, show } = start({ tabs: [], active: null });
    await show({ to: "welcome" });
    expect(h.gone).toEqual([]);
    follower.accepted(push([row(3)], 3));
    await Promise.resolve();
    expect(h.gone).toEqual([{ url: "/pr/3/overview", replace: true }]);
  });

  it("replaces a visit to /welcome with the active tab's last page", async () => {
    const { h, show } = start();
    await show({ to: "welcome" });
    expect(h.gone).toEqual([{ url: "/pr/1/overview", replace: true }]);
  });
});

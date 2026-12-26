import { describe, expect, it } from "bun:test";
import type { Command } from "$lib/protocol/generated/Command";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabRow } from "$lib/protocol/generated/TabRow";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { resourceKeyId } from "$lib/stores/resourceStore";
import { TabData } from "./tabData";
import { TourNormaliser } from "./tourNormaliser";

const row = (key: number, prNumber: number | null): TabRow => ({
  key,
  kind: prNumber === null ? "branch" : "remote_pr",
  label: `ledger ${key}`,
  repo_root: "/home/dev/ledger",
  branch: "feature/invoices",
  pr_number: prNumber,
  remote: "northwind/ledger",
  live_branch: null,
  change_token: "t",
});

function fakeStore(tourScope: string) {
  const values = new Map<string, Versioned<Resource>>();
  const listeners = new Map<string, Set<(entry: Versioned<Resource>) => void>>();
  const sent: Command[] = [];
  const store = {
    get: (key: ResourceKey) => values.get(resourceKeyId(key)),
    load: async (key: ResourceKey): Promise<Resource | undefined> =>
      key.kind === "annotations" ? ({ kind: "annotations", tour: { scope: tourScope } } as unknown as Resource) : undefined,
    onAccept(key: ResourceKey, listener: (entry: Versioned<Resource>) => void) {
      const id = resourceKeyId(key);
      const set = listeners.get(id) ?? new Set();
      set.add(listener);
      listeners.set(id, set);
      return () => set.delete(listener);
    },
    send: async (command: Command) => {
      sent.push(command);
      return { changed: [], created: null };
    },
  };
  const accept = (key: ResourceKey, value: Resource, version = 1) => {
    const entry = { key, version, value };
    values.set(resourceKeyId(key), entry);
    for (const listener of listeners.get(resourceKeyId(key)) ?? []) listener(entry);
  };
  const diff = (tab: number, mode: string, version = 1) =>
    accept({ kind: "diff", tab }, { kind: "diff", mode } as unknown as Resource, version);
  const tabs = (rows: TabRow[]) => accept({ kind: "tabs" }, { kind: "tabs", tabs: rows, active: rows[0]?.key ?? null });
  const listening = () => [...listeners.values()].reduce((n, set) => n + set.size, 0);
  return { store, sent, diff, tabs, listening };
}

const settle = () => new Promise((done) => setTimeout(done, 0));

function normaliserOver(fake: ReturnType<typeof fakeStore>) {
  const toasts: string[] = [];
  const logged: string[] = [];
  const normaliser = new TourNormaliser({
    resources: fake.store,
    toasts: { error: (text) => toasts.push(text) },
    log: (message) => logged.push(message),
  });
  return { normaliser, toasts, logged };
}

function start(tourScope = "branch") {
  const fake = fakeStore(tourScope);
  const { normaliser, toasts, logged } = normaliserOver(fake);
  let shown = 1;
  const data = new TabData({ tab: () => shown, resources: fake.store, normaliser });
  return { ...fake, data, normaliser, toasts, logged, show: (tab: number) => (shown = tab) };
}

describe("TabData", () => {
  it("reads its tab through the getter", () => {
    const { data, show } = start();
    expect(data.key).toBe(1);
    show(2);
    expect(data.key).toBe(2);
  });

  it("sends exactly one normalising set_mode to a tab first seen in Tour", async () => {
    const { tabs, diff, sent } = start();
    tabs([row(1, null)]);
    diff(1, "tour");
    diff(1, "tour", 2);
    await settle();
    expect(sent).toEqual([{ kind: "set_diff_mode", tab: 1, mode: "branch", prNumber: null }]);
  });

  it("takes a PR tour to the PR diff with its number", async () => {
    const { tabs, diff, sent } = start("pr");
    tabs([row(1, 42)]);
    diff(1, "tour");
    await settle();
    expect(sent).toEqual([{ kind: "set_diff_mode", tab: 1, mode: "pr_diff", prNumber: 42 }]);
  });

  it("leaves a tab first seen outside Tour, even when it enters Tour later", async () => {
    const { tabs, diff, sent } = start();
    tabs([row(1, null)]);
    diff(1, "branch");
    diff(1, "tour", 2);
    await settle();
    expect(sent).toEqual([]);
  });

  it("sees a diff that was held before it was built", async () => {
    const fake = fakeStore("branch");
    fake.tabs([row(3, null)]);
    fake.diff(3, "tour");
    new TabData({ tab: () => 3, resources: fake.store, normaliser: normaliserOver(fake).normaliser });
    await settle();
    expect(fake.sent).toEqual([{ kind: "set_diff_mode", tab: 3, mode: "branch", prNumber: null }]);
  });

  it("normalises the tab the reader has open on its Tour page too", async () => {
    const { tabs, diff, sent } = start("pr");
    tabs([row(1, 42)]);
    diff(1, "tour");
    await settle();
    expect(sent).toEqual([{ kind: "set_diff_mode", tab: 1, mode: "pr_diff", prNumber: 42 }]);
  });

  it("stops listening for closed tabs and on stop", () => {
    const { tabs, data, listening } = start();
    tabs([row(1, null), row(2, null)]);
    expect(listening()).toBe(3);
    tabs([row(2, null)]);
    expect(listening()).toBe(2);
    data.stop();
    expect(listening()).toBe(0);
  });

  it("does not normalise again when the tab layout remounts over the same normaliser", async () => {
    const { tabs, diff, sent, data, normaliser, store } = start("branch");
    tabs([row(1, null), row(2, null)]);
    diff(1, "tour");
    diff(2, "branch");
    data.stop();
    new TabData({ tab: () => 2, resources: store, normaliser });
    diff(1, "tour", 2);
    await settle();
    expect(sent).toEqual([{ kind: "set_diff_mode", tab: 1, mode: "branch", prNumber: null }]);
  });

  it("forgets a closed tab, so a new tab with its key is seen afresh", async () => {
    const { tabs, diff, sent } = start();
    tabs([row(1, null)]);
    diff(1, "branch");
    tabs([]);
    diff(1, "tour", 2);
    tabs([row(1, null)]);
    await settle();
    expect(sent).toEqual([{ kind: "set_diff_mode", tab: 1, mode: "branch", prNumber: null }]);
  });

  it("toasts a refused normalise without the backend's message, and logs the message", async () => {
    const { tabs, diff, toasts, logged, store } = start();
    store.send = async () => {
      throw new Error("/home/dev/ledger is locked");
    };
    tabs([row(1, null)]);
    diff(1, "tour");
    await settle();
    expect(toasts).toEqual(["The tab's diff source did not change. The log has the details."]);
    expect(logged).toEqual(["/home/dev/ledger is locked"]);
  });
});

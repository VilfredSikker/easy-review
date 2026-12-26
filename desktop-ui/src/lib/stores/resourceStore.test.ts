import { describe, expect, it } from "bun:test";
import { resourceClient, type Invoke } from "$lib/protocol/client";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceChanged } from "$lib/protocol/generated/ResourceChanged";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { ResourceStore } from "./resourceStore";
import { NO_BROWSER, NO_NAV } from "./browserView";

const TABS: ResourceKey = { kind: "tabs" };

function fakeBackend() {
  let version = 1;
  let tabs = [1];
  const calls: string[] = [];
  let handler: ((changed: ResourceChanged[]) => void) | null = null;
  let attach: () => void = () => {};
  const attached = new Promise<void>((resolve) => (attach = resolve));
  let ack: ResourceChanged[] = [];

  const run: Invoke = async <T,>(command: string, args: Record<string, unknown>): Promise<T> => {
    calls.push(command);
    const keys = (args.keys ?? []) as ResourceKey[];
    switch (command) {
      case "er_fetch":
        return keys.map((key) => ({
          key,
          version,
          value: { kind: "tabs", tabs: [...tabs], active: tabs[0] ?? null },
        })) as T;
      case "er_versions":
        return keys.map(() => version) as T;
      case "er_send":
        return { changed: ack, created: null } as T;
      default:
        throw Object.assign(new Error(`${command} is not a resource command`), { kind: "unsupported" });
    }
  };
  const client = resourceClient(run, async (_event, h) => {
    await attached;
    handler = (changed) => h({ payload: changed });
    return () => (handler = null);
  });
  return {
    client,
    calls,
    attach,
    /** The resource moves to a new version; the push is held back. */
    move(next: number[]) {
      version += 1;
      tabs = next;
      return version;
    },
    push(changed: ResourceChanged[]) {
      handler?.(changed);
    },
    ackWith(changed: ResourceChanged[]) {
      ack = changed;
    },
    get version() {
      return version;
    },
  };
}

const settle = () => new Promise((r) => setTimeout(r, 0));

function heldTabs(store: ResourceStore): Versioned<Resource> | undefined {
  return store.get(TABS);
}

describe("ResourceStore", () => {
  it("refetches a shown key only when a pushed version is above the one held", async () => {
    const backend = fakeBackend();
    const store = new ResourceStore(backend.client, 60_000);
    store.show(TABS);
    backend.attach();
    await store.start();
    await settle();
    const fetchesBefore = backend.calls.filter((c) => c === "er_fetch").length;

    backend.push([{ key: TABS, version: backend.version }]);
    backend.push([{ key: TABS, version: backend.version - 1 }]);
    await settle();
    expect(backend.calls.filter((c) => c === "er_fetch").length).toBe(fetchesBefore);

    const next = backend.move([1, 2]);
    backend.push([{ key: TABS, version: next }]);
    await settle();
    expect(backend.calls.filter((c) => c === "er_fetch").length).toBe(fetchesBefore + 1);
    expect(heldTabs(store)?.version).toBe(next);
    store.stop();
  });

  it("fetches nothing for a key no one shows", async () => {
    const backend = fakeBackend();
    const store = new ResourceStore(backend.client, 60_000);
    backend.attach();
    await store.start();
    backend.push([{ key: TABS, version: backend.move([3]) }]);
    await settle();
    expect(backend.calls).not.toContain("er_fetch");
    store.stop();
  });

  it("refreshes on the safety net through er_versions and er_fetch, never poll", async () => {
    const backend = fakeBackend();
    const store = new ResourceStore(backend.client, 5);
    store.show(TABS);
    backend.attach();
    await store.start();
    await settle();
    backend.calls.length = 0;

    const next = backend.move([1, 4]);
    await new Promise((r) => setTimeout(r, 30));
    store.stop();

    expect(backend.calls).toContain("er_versions");
    expect(backend.calls).toContain("er_fetch");
    expect(backend.calls).not.toContain("poll");
    expect(heldTabs(store)?.version).toBe(next);
  });

  it("catches a push sent before the listener attached with one version check", async () => {
    const backend = fakeBackend();
    // The safety net is far off, so only the attach-time check can catch it.
    const store = new ResourceStore(backend.client, 60_000);
    store.show(TABS);
    await settle();
    const started = store.start();
    const next = backend.move([7, 8]);
    backend.push([{ key: TABS, version: next }]);
    backend.attach();
    await started;
    await settle();

    expect(heldTabs(store)?.version).toBe(next);
    store.stop();
  });

  it("asks a rechecked key's version and refetches it once it moved, with no push", async () => {
    const backend = fakeBackend();
    const store = new ResourceStore(backend.client, 60_000);
    store.show(TABS);
    await settle();
    backend.calls.length = 0;

    const next = backend.move([2]);
    store.recheck([TABS]);
    await settle();

    expect(backend.calls).toEqual(["er_versions", "er_fetch"]);
    expect(heldTabs(store)?.version).toBe(next);
  });

  it("refetches what an Ack names before any push arrives", async () => {
    const backend = fakeBackend();
    const store = new ResourceStore(backend.client, 60_000);
    store.show(TABS);
    backend.attach();
    await store.start();
    await settle();

    const next = backend.move([1, 2, 3]);
    backend.ackWith([{ key: TABS, version: next }]);
    await store.send({ kind: "reload_settings" });
    await settle();

    expect(heldTabs(store)?.version).toBe(next);
    const value = heldTabs(store)?.value;
    expect(value?.kind === "tabs" ? value.tabs : null).toEqual([1, 2, 3]);
    store.stop();
  });

  it("resolves a wait for a version once that version is held", async () => {
    const backend = fakeBackend();
    const store = new ResourceStore(backend.client, 60_000);
    store.show(TABS);
    await settle();
    const next = backend.move([5]);
    let done = false;
    const waited = store.whenAt(TABS, next).then(() => (done = true));
    await settle();
    expect(done).toBe(false);
    store.applyChanges([{ key: TABS, version: next }]);
    await waited;
    expect(heldTabs(store)?.version).toBe(next);
    // A key no one shows has nothing to wait for.
    await store.whenAt({ kind: "settings" }, 99);
  });

  it("drops a key's content once the linger after its last holder's release ends", async () => {
    const backend = fakeBackend();
    const store = new ResourceStore(backend.client, 60_000, undefined, 20);
    const first = store.show(TABS);
    const second = store.show(TABS);
    await settle();
    first();
    expect(heldTabs(store)).toBeDefined();
    second();
    expect(heldTabs(store)).toBeDefined();
    await new Promise((r) => setTimeout(r, 40));
    expect(heldTabs(store)).toBeUndefined();
  });

  it("keeps each tab's newest view while a fetch for an older one is in flight", async () => {
    const versions = new Map<number, number>([
      [1, 1],
      [2, 1],
    ]);
    const gates: (() => void)[] = [];
    let hold = false;
    let pushed: ((changed: ResourceChanged[]) => void) | null = null;
    const tabOf = (key: ResourceKey) => (key.kind === "view" ? key.tab : 0);
    const run: Invoke = async <T,>(command: string, args: Record<string, unknown>): Promise<T> => {
      const keys = (args.keys ?? []) as ResourceKey[];
      if (command === "er_versions") return keys.map((key) => versions.get(tabOf(key)) ?? 0) as T;
      if (command !== "er_fetch") throw new Error(`${command} is not used here`);
      const reply = keys.map((key) => {
        const version = versions.get(tabOf(key)) ?? 0;
        const nav = { ...NO_NAV, document: version };
        return { key, version, value: { kind: "view", browser: { ...NO_BROWSER, nav } } };
      });
      if (!hold) return reply as T;
      return new Promise<T>((resolve) => gates.push(() => resolve(reply as T)));
    };
    const client = resourceClient(run, async (_event, h) => {
      pushed = (changed) => h({ payload: changed });
      return () => (pushed = null);
    });
    const store = new ResourceStore(client, 60_000);
    const view = (tab: number): ResourceKey => ({ kind: "view", tab });
    store.show(view(1));
    store.show(view(2));
    await store.start();
    await settle();
    const document = (tab: number) => {
      const held = store.get(view(tab))?.value;
      return held?.kind === "view" ? held.browser.nav.document : null;
    };
    expect([document(1), document(2)]).toEqual([1, 1]);

    hold = true;
    versions.set(1, 2);
    pushed?.([{ key: view(1), version: 2 }]);
    await settle();
    versions.set(1, 3);
    pushed?.([{ key: view(1), version: 3 }]);
    pushed?.([{ key: view(1), version: 2 }]);
    await settle();
    while (gates.length > 0) {
      gates.shift()?.();
      await settle();
    }
    expect([document(1), document(2)]).toEqual([3, 1]);
    expect(store.get(view(1))?.version).toBe(3);
    store.stop();
  });
});

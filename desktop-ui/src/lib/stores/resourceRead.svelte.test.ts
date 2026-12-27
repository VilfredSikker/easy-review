import { plugin } from "bun";
import { describe, expect, it, mock } from "bun:test";
import { compileModule } from "svelte/compiler";
import type { ResourceClient } from "$lib/protocol/client";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceChanged } from "$lib/protocol/generated/ResourceChanged";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Versioned } from "$lib/protocol/generated/Versioned";

plugin({
  name: "resource-read-runes",
  setup(build) {
    build.onLoad({ filter: /resourceReadFixture\.svelte\.ts$/ }, async ({ path }) => {
      const ts = await Bun.file(path).text();
      const js = new Bun.Transpiler({ loader: "ts" }).transformSync(ts);
      return { contents: compileModule(js, { generate: "client", filename: path }).js.code, loader: "js" };
    });
  },
});

void mock.module("svelte/reactivity", () => import("../../../node_modules/svelte/src/reactivity/index-client.js"));

const { ResourceStore } = await import("./resourceStore");
const { readers } = await import("./resourceReadFixture.svelte");
const { flush } = (await import("../../../node_modules/svelte/src/internal/client/index.js")) as { flush: () => void };

const TABS: ResourceKey = { kind: "tabs" };
const PROJECTS: ResourceKey = { kind: "projects" };
const LINGER = 40;

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));
const wait = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));

function fakeBackend() {
  const versions = new Map<string, number>();
  const calls: { command: "fetch" | "versions"; kinds: string[] }[] = [];
  let push: ((changed: ResourceChanged[]) => void) | null = null;
  let gate: Promise<void> | null = null;
  let open = () => {};
  const versionOf = (key: ResourceKey) => versions.get(key.kind) ?? 1;
  const client: ResourceClient = {
    send: () => Promise.resolve({ changed: [], created: null }),
    fetch: async (keys) => {
      calls.push({ command: "fetch", kinds: keys.map((key) => key.kind) });
      const answer = keys.map(
        (key) => ({ key, version: versionOf(key), value: { kind: "tabs", tabs: [1], active: 1 } }) as Versioned<Resource>,
      );
      const waiting = gate;
      gate = null;
      await waiting;
      return answer;
    },
    versions: (keys) => {
      calls.push({ command: "versions", kinds: keys.map((key) => key.kind) });
      return Promise.resolve(keys.map(versionOf));
    },
    onChanged: (handler) => {
      push = handler;
      return Promise.resolve(() => (push = null));
    },
  };
  return {
    client,
    calls,
    count: (command: "fetch" | "versions") => calls.filter((call) => call.command === command).length,
    move(key: ResourceKey) {
      const next = versionOf(key) + 1;
      versions.set(key.kind, next);
      return next;
    },
    push(key: ResourceKey) {
      push?.([{ key, version: versionOf(key) }]);
    },
    holdNextFetch() {
      gate = new Promise<void>((done) => (open = done));
    },
    releaseFetch() {
      open();
    },
  };
}

async function started() {
  const backend = fakeBackend();
  const store = new ResourceStore(backend.client, 60_000, undefined, LINGER);
  await store.start();
  return { backend, store };
}

describe("ResourceStore.read", () => {
  it("holds a key while it is read", async () => {
    const { backend, store } = await started();
    const view = readers(store, [TABS]);
    await settle();
    expect(backend.count("fetch")).toBe(1);
    expect(view.painted(0)).toBe(1);

    const next = backend.move(TABS);
    backend.push(TABS);
    await settle();
    expect(backend.count("fetch")).toBe(2);
    expect(view.painted(0)).toBe(next);
    view.stop();
    store.stop();
  });

  it("releases a key a microtask after its last reader goes", async () => {
    const { backend, store } = await started();
    const view = readers(store, [TABS]);
    await settle();

    const before = view.runs(0);
    view.set(0, null);
    while (view.runs(0) === before) await Promise.resolve();
    backend.move(TABS);
    backend.push(TABS);
    expect(backend.count("fetch")).toBe(2);
    await settle();

    backend.move(TABS);
    backend.push(TABS);
    await settle();
    expect(backend.count("fetch")).toBe(2);
    view.stop();
    store.stop();
  });

  it("fetches nothing for a pushed key while it lingers, and keeps its value", async () => {
    const { backend, store } = await started();
    const view = readers(store, [TABS]);
    await settle();
    view.set(0, null);
    await settle();
    const before = backend.calls.length;

    backend.move(TABS);
    backend.push(TABS);
    await settle();
    expect(backend.calls.length).toBe(before);
    expect(store.get(TABS)?.version).toBe(1);
    view.stop();
    store.stop();
  });

  it("paints the held value on a re-show in the window and sends exactly one versions call", async () => {
    const { backend, store } = await started();
    const view = readers(store, [TABS]);
    await settle();
    view.set(0, null);
    await settle();
    backend.calls.length = 0;

    view.set(0, TABS);
    flush();
    expect(view.painted(0)).toBe(1);
    await settle();
    expect(backend.calls).toEqual([{ command: "versions", kinds: ["tabs"] }]);
    view.stop();
    store.stop();
  });

  it("refetches a re-shown key only when its version moved", async () => {
    const { backend, store } = await started();
    const view = readers(store, [TABS]);
    await settle();
    view.set(0, null);
    await settle();
    const next = backend.move(TABS);
    backend.calls.length = 0;

    view.set(0, TABS);
    await settle();
    expect(backend.calls).toEqual([
      { command: "versions", kinds: ["tabs"] },
      { command: "fetch", kinds: ["tabs"] },
    ]);
    expect(view.painted(0)).toBe(next);
    view.stop();
    store.stop();
  });

  it("deletes a key the linger outlived, and fetches it again on the next read", async () => {
    const { backend, store } = await started();
    const view = readers(store, [TABS]);
    await settle();
    view.set(0, null);
    await settle();
    expect(store.get(TABS)).toBeDefined();

    await wait(LINGER * 2);
    expect(store.get(TABS)).toBeUndefined();
    backend.calls.length = 0;
    view.set(0, TABS);
    await settle();
    expect(backend.calls).toEqual([{ command: "fetch", kinds: ["tabs"] }]);
    view.stop();
    store.stop();
  });

  it("keeps both keys held when two readers swap them in one tick", async () => {
    const { backend, store } = await started();
    const view = readers(store, [TABS, PROJECTS]);
    await settle();
    backend.calls.length = 0;

    view.set(0, PROJECTS);
    view.set(1, TABS);
    await settle();
    expect(backend.calls).toEqual([]);

    backend.move(TABS);
    backend.move(PROJECTS);
    backend.push(TABS);
    backend.push(PROJECTS);
    await settle();
    expect(backend.count("fetch")).toBe(2);
    view.stop();
    store.stop();
  });

  it("loads a key outside a reactive context, then lets it linger", async () => {
    const { backend, store } = await started();
    const loaded = await store.load(TABS);
    expect(loaded?.kind).toBe("tabs");
    expect(backend.count("fetch")).toBe(1);

    backend.move(TABS);
    backend.push(TABS);
    await settle();
    expect(backend.count("fetch")).toBe(1);
    store.stop();
  });

  it("loads a lingering key at the version its recheck found", async () => {
    const { backend, store } = await started();
    await store.load(TABS);
    const next = backend.move(TABS);
    await store.load(TABS);
    expect(store.get(TABS)?.version).toBe(next);
    store.stop();
  });

  it("calls an accept listener with each newer value until it unsubscribes", async () => {
    const { backend, store } = await started();
    const accepted: number[] = [];
    const off = store.onAccept(TABS, (entry) => accepted.push(entry.version));
    const release = store.show(TABS);
    await settle();
    backend.move(TABS);
    backend.push(TABS);
    await settle();
    off();
    backend.move(TABS);
    backend.push(TABS);
    await settle();
    expect(accepted).toEqual([1, 2]);
    release();
    store.stop();
  });

  it("keeps no subscriber for a key read outside a reactive context", async () => {
    const { store } = await started();
    expect(store.read(TABS)).toBeUndefined();
    expect((store as unknown as { subscribers: Map<string, unknown> }).subscribers.size).toBe(0);
    store.stop();
  });

  it("clears the linger timers on stop", async () => {
    const { store } = await started();
    await store.load(TABS);
    expect(store.get(TABS)).toBeDefined();
    store.stop();
    expect(store.get(TABS)).toBeUndefined();
    expect((store as unknown as { lingering: Map<string, unknown> }).lingering.size).toBe(0);
  });

  it("loads the version a recheck found even when an older fetch was in flight", async () => {
    const { backend, store } = await started();
    backend.holdNextFetch();
    const release = store.show(TABS);
    await settle();
    release();
    await settle();
    const next = backend.move(TABS);
    const loading = store.load(TABS);
    await settle();
    backend.releaseFetch();
    const loaded = await loading;
    expect(loaded?.kind).toBe("tabs");
    expect(store.get(TABS)?.version).toBe(next);
    store.stop();
  });

  it("calls every accept listener when one of them throws", async () => {
    const backend = fakeBackend();
    const reported: string[] = [];
    const store = new ResourceStore(backend.client, 60_000, (e) => reported.push(e.message), LINGER);
    await store.start();
    const accepted: number[] = [];
    store.onAccept(TABS, () => {
      throw new Error("northwind listener");
    });
    store.onAccept(TABS, (entry) => accepted.push(entry.version));
    const release = store.show(TABS);
    await settle();
    expect(accepted).toEqual([1]);
    expect(store.get(TABS)?.version).toBe(1);
    expect(reported).toEqual(["onAccept listener failed: Error: northwind listener"]);
    release();
    store.stop();
  });
});

import { plugin } from "bun";
import { describe, expect, it, mock } from "bun:test";
import { compileModule } from "svelte/compiler";
import type { ResourceClient } from "$lib/protocol/client";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceChanged } from "$lib/protocol/generated/ResourceChanged";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Versioned } from "$lib/protocol/generated/Versioned";

plugin({
  name: "list-gate-fixture-runes",
  setup(build) {
    build.onLoad({ filter: /diffList\/listGateFixture\.svelte\.ts$/ }, async ({ path }) => {
      const ts = await Bun.file(path).text();
      const js = new Bun.Transpiler({ loader: "ts" }).transformSync(ts);
      return { contents: compileModule(js, { generate: "client", filename: path }).js.code, loader: "js" };
    });
  },
});

void mock.module("svelte/reactivity", () => import("../../../node_modules/svelte/src/reactivity/index-client.js"));

const { ResourceStore } = await import("$lib/stores/resourceStore");
const { gatedList } = await import("./listGateFixture.svelte");
const { flush } = (await import("../../../node_modules/svelte/src/internal/client/index.js")) as { flush: () => void };

const DIFF: ResourceKey = { kind: "diff", tab: 7 };
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

function fakeBackend() {
  let version = 1;
  const calls: string[] = [];
  let push: ((changed: ResourceChanged[]) => void) | null = null;
  const client: ResourceClient = {
    send: () => Promise.resolve({ changed: [], created: null }),
    fetch: (keys) => {
      calls.push("fetch");
      const value = { kind: "diff", files: [{ path: `src/ledger/posting-v${version}.ts` }] };
      return Promise.resolve(keys.map((key) => ({ key, version, value }) as unknown as Versioned<Resource>));
    },
    versions: (keys) => {
      calls.push("versions");
      return Promise.resolve(keys.map(() => version));
    },
    onChanged: (handler) => {
      push = handler;
      return Promise.resolve(() => (push = null));
    },
  };
  return {
    client,
    calls,
    change() {
      version += 1;
      push?.([{ key: DIFF, version }]);
    },
  };
}

describe("ListGate", () => {
  it("holds no key while hidden and paints the last rows it read", async () => {
    const backend = fakeBackend();
    const store = new ResourceStore(backend.client, 60_000, undefined, 60_000);
    await store.start();
    const list = gatedList(store, DIFF);
    await settle();
    expect(list.painted()).toEqual(["src/ledger/posting-v1.ts"]);
    expect(backend.calls).toEqual(["fetch"]);

    list.show(false);
    flush();
    await settle();
    const readsWhenHidden = list.reads();
    backend.calls.length = 0;

    backend.change();
    await settle();
    backend.change();
    await settle();
    expect(backend.calls).toEqual([]);
    expect(list.reads()).toBe(readsWhenHidden);
    expect(list.painted()).toEqual(["src/ledger/posting-v1.ts"]);

    list.show(true);
    flush();
    await settle();
    expect(backend.calls).toEqual(["versions", "fetch"]);
    expect(list.painted()).toEqual(["src/ledger/posting-v3.ts"]);
    list.stop();
    store.stop();
  });

  it("keeps only the keys of the last pass for the hidden list", async () => {
    const { ListGate } = await import("./listGate");
    const other: ResourceKey = { kind: "diff", tab: 8 };
    const value = (tab: number) => ({ key: { kind: "diff", tab }, version: 1, value: { kind: "diff", files: [] } }) as unknown as Versioned<Resource>;
    let shown = true;
    let keys: readonly ResourceKey[] = [DIFF];
    const gate = new ListGate({ read: (key) => value((key as { tab: number }).tab) }, () => shown, () => keys);
    gate.read(DIFF);
    keys = [other];
    gate.read(other);
    shown = false;
    expect(gate.read(DIFF)).toBeUndefined();
    expect(gate.read(other)).toEqual(value(8));
  });
});

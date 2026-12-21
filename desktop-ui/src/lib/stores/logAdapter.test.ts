import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { resourceClient, type Invoke } from "$lib/protocol/client";
import type { Log } from "$lib/protocol/generated/Log";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import { LogAdapter, logKey } from "./logAdapter";
import { ResourceStore } from "./resourceStore";

const settle = () => new Promise((r) => setTimeout(r, 0));
const KEY = 5;

const LOG: Log = {
  entries: [{ entry: "commit", sha: "abc", short_sha: "abc", subject: "s", author: "a", at: "" }],
};

function backend(version: number, log: Log) {
  const fetched: ResourceKey[] = [];
  const run: Invoke = async <T,>(command: string, args: Record<string, unknown>): Promise<T> => {
    if (command === "er_fetch") {
      const keys = (args.keys ?? []) as ResourceKey[];
      fetched.push(...keys);
      return keys.map((key) => ({ key, version, value: { kind: "log", ...log } })) as T;
    }
    throw Object.assign(new Error(`unexpected ${command}`), { kind: "unsupported" });
  };
  return { fetched, store: new ResourceStore(resourceClient(run, async () => () => {}), 60_000) };
}

describe("the Log adapter", () => {
  it("reads the active tab's log(tab) once it is shown", async () => {
    const { store, fetched } = backend(3, LOG);
    const adapter = new LogAdapter({ store, activeKey: () => KEY });
    expect(adapter.log).toBeNull();
    expect(adapter.loading).toBe(true);
    const release = store.show(logKey(KEY));
    await settle();
    expect(fetched).toEqual([{ kind: "log", tab: KEY }]);
    expect(adapter.log?.entries).toEqual(LOG.entries);
    expect(adapter.loading).toBe(false);
    release();
  });

  it("reads version 0 as a tab still loading, not an empty Log", async () => {
    const { store } = backend(0, { entries: [] });
    const adapter = new LogAdapter({ store, activeKey: () => KEY });
    const release = store.show(logKey(KEY));
    await settle();
    expect(adapter.log).toBeNull();
    expect(adapter.loading).toBe(true);
    release();
  });

  it("reads nothing and is not loading with no active tab", () => {
    const { store } = backend(3, LOG);
    const adapter = new LogAdapter({ store, activeKey: () => null });
    expect(adapter.log).toBeNull();
    expect(adapter.loading).toBe(false);
  });

  it("shows log(tab) only while the Log is the main view, through the resource store", () => {
    const src = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "logResource.svelte.ts"), "utf8");
    expect(src).toContain('if (app.mainView !== "log") return;');
    expect(src).toContain("resources.show(logKey(key))");
    expect(src).not.toMatch(/setInterval|setTimeout|er_fetch/);
  });
});

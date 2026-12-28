import { describe, expect, it } from "bun:test";
import type { Hunk } from "$lib/protocol/generated/Hunk";
import { HunkSignals, TrackedHunkCache, type Signal } from "./hunkSignals";

class Counted implements Signal {
  reads = 0;
  bumps = 0;
  read(): void {
    this.reads += 1;
  }
  bump(): void {
    this.bumps += 1;
  }
}

function signals() {
  const made: Counted[] = [];
  const hub = new HunkSignals(() => {
    const signal = new Counted();
    made.push(signal);
    return signal;
  });
  return { hub, made, missing: made[0] };
}

const hunk = (text: string): Hunk[] =>
  [{ header: "@@ -1 +1 @@", old_start: 1, old_count: 1, new_start: 1, new_count: 1, lines: [{ text }] }] as unknown as Hunk[];

describe("HunkSignals", () => {
  it("wakes a missing hash's readers only when that hash arrives", () => {
    const { hub, missing } = signals();
    hub.read("a");
    expect(hub.moved(["z"])).toBe(0);
    expect(missing.bumps).toBe(0);
    hub.moved(["a"]);
    expect(missing.bumps).toBe(1);
  });

  it("wakes only the readers of a held hash that moved", () => {
    const { hub, made } = signals();
    hub.moved(["a", "b"]);
    const [, a, b] = made;
    hub.read("a");
    hub.read("b");
    expect(a.reads).toBe(1);
    expect(b.reads).toBe(1);
    expect(hub.moved(["a"])).toBe(1);
    expect(a.bumps).toBe(1);
    expect(b.bumps).toBe(0);
  });
});

describe("HunkSignals eviction", () => {
  it("wakes an evicted hash's readers once, then forgets its signal", () => {
    const { hub, made, missing } = signals();
    hub.moved(["a"]);
    const a = made[1];
    hub.read("a");
    hub.moved([], new Set(["a"]));
    expect(a.bumps).toBe(1);
    hub.read("a");
    expect(a.reads).toBe(1);
    expect(missing.reads).toBe(1);
    hub.moved(["a"]);
    expect(missing.bumps).toBe(1);
    expect(made).toHaveLength(3);
  });
});

describe("TrackedHunkCache", () => {
  it("names the hashes a batch put", () => {
    const cache = new TrackedHunkCache();
    cache.put("a", hunk("x"));
    cache.put("b", hunk("y"));
    expect(cache.drain()).toEqual({ put: ["a", "b"], evicted: new Set() });
    expect(cache.drain()).toEqual({ put: [], evicted: new Set() });
  });

  it("names a hash the bound evicted, so its reader sees it go", () => {
    const cache = new TrackedHunkCache(200);
    cache.put("a", hunk("x".repeat(20)));
    cache.drain();
    cache.put("b", hunk("y".repeat(20)));
    expect(cache.has("a")).toBe(false);
    expect(cache.drain()).toEqual({ put: ["b"], evicted: new Set(["a"]) });
  });
});

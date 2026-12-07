import { describe, expect, it } from "bun:test";
import { countKept, shareArray, shareUnchanged, shallowEqual } from "./viewShare";

describe("shareUnchanged", () => {
  it("returns the previous view when a rebuild produced equal fields", () => {
    const rows = [{ path: "a" }, { path: "b" }];
    const prev = { files: rows, stats: { n: 1 }, mode: "branch" };
    const next = { files: [{ path: "a" }, { path: "b" }], stats: { n: 1 }, mode: "branch" };
    const shared = shareUnchanged(prev, next);
    expect(shared.view).toBe(prev);
    expect(shared.changed).toEqual([]);
  });

  it("keeps each unchanged field and replaces the changed one", () => {
    const a = { path: "a", hunks: [] };
    const prev = { files: [a, { path: "b", hunks: [] }], ai: { high: 0 }, mode: "branch" };
    const b = { path: "b", hunks: [1] };
    const next = { files: [{ ...a }, b], ai: { high: 0 }, mode: "branch" };
    const shared = shareUnchanged(prev, next);
    expect(shared.view).not.toBe(prev);
    expect(shared.changed).toEqual(["files"]);
    expect(shared.view.ai).toBe(prev.ai);
    expect(shared.view.files[0]).toBe(a);
    expect(shared.view.files[1]).toBe(b);
  });

  it("names a field that appeared or went away", () => {
    expect(shareUnchanged({ a: 1 } as Record<string, number>, { b: 1 }).changed.sort()).toEqual(["a", "b"]);
  });

  it("compares nested objects by identity, one level down", () => {
    const deep = { inner: { n: 1 } };
    expect(shallowEqual(deep, { inner: { n: 1 } })).toBe(false);
    expect(shallowEqual(deep, { inner: deep.inner })).toBe(true);
    expect(shallowEqual([1], [1])).toBe(false);
  });
});

describe("shareArray", () => {
  it("returns the previous array when every element is equal", () => {
    const prev = [{ id: 1 }, { id: 2 }];
    expect(shareArray(prev, [{ id: 1 }, { id: 2 }])).toBe(prev);
  });

  it("returns a new array when the length moved, keeping equal elements", () => {
    const prev = [{ id: 1 }];
    const next = shareArray(prev, [{ id: 1 }, { id: 2 }]);
    expect(next).not.toBe(prev);
    expect(next[0]).toBe(prev[0]);
  });
});

describe("countKept", () => {
  it("counts the elements a rebuild kept", () => {
    const a = {};
    expect(countKept([a, {}], [a, {}])).toBe(1);
    expect(countKept(undefined, [a])).toBe(0);
  });
});

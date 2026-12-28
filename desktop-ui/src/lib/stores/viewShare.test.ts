import { describe, expect, it } from "bun:test";
import { countKept, rebuildView, shareArray, shareUnchanged, shallowEqual } from "./viewShare";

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

describe("shareArray and shallowEqual edges", () => {
  it("returns a new array when the next one is a shorter prefix of the previous", () => {
    const prev = [{ id: 1 }, { id: 2 }];
    const next = shareArray(prev, [{ id: 1 }]);
    expect(next).not.toBe(prev);
    expect(next).toHaveLength(1);
    expect(next[0]).toBe(prev[0]);
  });

  it("does not call an object that gained a key equal", () => {
    expect(shallowEqual({ x: 1 }, { x: 1, y: 2 })).toBe(false);
    expect(shallowEqual({ x: 1, y: 2 }, { x: 1 })).toBe(false);
  });
});

describe("rebuildView", () => {
  type View = { files: { path: string }[]; mode: string; ai: { high: number } };
  const base = (): View => ({ files: [], mode: "branch", ai: { high: 0 } });

  it("keeps the previous view when the overlays rebuilt equal fields", () => {
    let high = 0;
    const overlays = [
      (view: View): View => ({ ...view, files: [{ path: "a" }] }),
      (view: View): View => ({ ...view, ai: { high } }),
    ];
    const first = rebuildView(null, overlays, base()).view;
    const second = rebuildView(first, overlays, base());
    expect(second.view).toBe(first);
    expect(second.changed).toEqual([]);
    high = 2;
    const third = rebuildView(first, overlays, base());
    expect(third.view).not.toBe(first);
    expect(third.view.ai.high).toBe(2);
    expect(third.view.files).toBe(first.files);
    expect(third.changed).toEqual(["ai"]);
  });

  it("applies the overlays in order", () => {
    const overlays = [(view: View): View => ({ ...view, mode: "staged" }), (view: View): View => ({ ...view, mode: `${view.mode}!` })];
    expect(rebuildView(null, overlays, base()).view.mode).toBe("staged!");
  });
});

describe("countKept", () => {
  it("counts the elements a rebuild kept", () => {
    const a = {};
    expect(countKept([a, {}], [a, {}])).toBe(1);
    expect(countKept(undefined, [a])).toBe(0);
  });
});

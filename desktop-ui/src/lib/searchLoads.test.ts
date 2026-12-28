import { describe, expect, it } from "bun:test";
import type { UsageLine } from "./referenceUsages";
import { keptStop, rowShift, SearchLoads, unsearchedCount, type SearchableFile } from "./searchLoads";

const stub = (path: string, over: Partial<SearchableFile> = {}): SearchableFile => ({
  path, cache_key: `h-${path}`, is_lazy_stub: true, compacted: false, ...over,
});
const paths = (files: SearchableFile[]) => files.map((f) => f.path);

describe("SearchLoads", () => {
  it("hands out unloaded files in batches, each once, from the file on screen", () => {
    const loads = new SearchLoads(2);
    const files = ["a", "b", "c", "d", "e"].map((p) => stub(p));
    expect(paths(loads.next("v", files, "d"))).toEqual(["d", "e"]);
    expect(paths(loads.next("v", files, "d"))).toEqual(["a", "b"]);
    expect(paths(loads.next("v", files, "d"))).toEqual(["c"]);
    expect(loads.next("v", files, "d")).toEqual([]);
  });

  it("leaves compacted files alone and counts them as not searched", () => {
    const files = [stub("a", { is_lazy_stub: false }), stub("lock", { is_lazy_stub: false, compacted: true }), stub("b")];
    expect(paths(new SearchLoads(9).next("v", files))).toEqual(["b"]);
    expect(unsearchedCount(files)).toBe(2);
  });

  it("stops once the cache drops a file it had loaded", () => {
    const loads = new SearchLoads(1);
    loads.next("v", [stub("a"), stub("b"), stub("c")]);
    expect(paths(loads.next("v", [stub("a", { is_lazy_stub: false }), stub("b"), stub("c")]))).toEqual(["b"]);
    expect(loads.next("v", [stub("a"), stub("b", { is_lazy_stub: false }), stub("c")])).toEqual([]);
  });

  it("asks again in another view and after a reset", () => {
    const loads = new SearchLoads(9);
    const files = [stub("a")];
    loads.next("v", files);
    expect(paths(loads.next("w", files))).toEqual(["a"]);
    loads.reset();
    expect(paths(loads.next("w", files))).toEqual(["a"]);
  });
});

describe("keptStop", () => {
  const line = (filePath: string, lineIdx: number): UsageLine => ({
    rowIdx: 0, filePath, lineNum: 1, text: "", hunkIdx: 0, lineIdx, ranges: [],
  });

  it("follows the active match when matches arrive before it", () => {
    const b = line("b", 3);
    expect(keptStop([b, b], [line("a", 1), line("a", 2), b, b], 1)).toBe(3);
  });

  it("keeps the index when the match is gone or nothing is active", () => {
    expect(keptStop([line("b", 3)], [line("a", 1)], 0)).toBe(0);
    expect(keptStop([line("b", 3)], [line("a", 1)], -1)).toBe(-1);
  });
});

describe("rowShift", () => {
  const laid = (rows: [string, string, number][]) => ({
    rows: rows.map(([identity, filePath]) => ({ identity, filePath })),
    offsets: rows.map(([, , top]) => top),
    fileStartRow: new Map(rows.map(([, filePath], i) => [filePath, i] as const).reverse()),
  });

  it("is how far the row at the top moved", () => {
    const before = laid([["fh:a", "a", 0], ["lazy:a", "a", 40], ["fh:b", "b", 100], ["b1", "b", 140]]);
    const after = laid([["fh:a", "a", 0], ["a1", "a", 40], ["fh:b", "b", 300], ["b1", "b", 340]]);
    expect(rowShift(before, after, 3)).toBe(200);
    expect(rowShift(before, after, 1)).toBe(0);
  });
});

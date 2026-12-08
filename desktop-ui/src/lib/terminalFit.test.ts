import { describe, expect, test } from "bun:test";
import { clampGrid, sameGrid } from "./terminalFit";

describe("clampGrid", () => {
  test("passes a valid proposal through", () => {
    expect(clampGrid({ cols: 90, rows: 12 })).toEqual({ cols: 90, rows: 12 });
  });
  test("raises to minimums", () => {
    expect(clampGrid({ cols: 5, rows: 2 })).toEqual({ cols: 20, rows: 4 });
  });
  test("ignores missing or degenerate proposals", () => {
    expect(clampGrid(undefined)).toBeNull();
    expect(clampGrid({ cols: NaN, rows: 5 })).toBeNull();
    expect(clampGrid({ cols: 0, rows: 5 })).toBeNull();
  });
});

describe("sameGrid", () => {
  test("compares dimensions", () => {
    expect(sameGrid({ cols: 1, rows: 2 }, { cols: 1, rows: 2 })).toBe(true);
    expect(sameGrid({ cols: 1, rows: 2 }, { cols: 1, rows: 3 })).toBe(false);
    expect(sameGrid(null, null)).toBe(false);
  });
});

import { describe, expect, test } from "bun:test";
import { clampGrid, createGridSender, sameGrid } from "./terminalFit";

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

describe("createGridSender", () => {
  const g = { cols: 80, rows: 24 };
  const tick = () => new Promise((r) => setTimeout(r, 15));

  test("sends once per changed grid", async () => {
    const calls: unknown[] = [];
    const s = createGridSender(async (x) => void calls.push(x), 1);
    s.push(g);
    await tick();
    s.push({ ...g });
    await tick();
    s.push({ cols: 90, rows: 24 });
    await tick();
    expect(calls).toEqual([g, { cols: 90, rows: 24 }]);
  });
  test("debounces rapid pushes to the last grid", async () => {
    const calls: unknown[] = [];
    const s = createGridSender(async (x) => void calls.push(x), 5);
    s.push({ cols: 50, rows: 10 });
    s.push(g);
    await new Promise((r) => setTimeout(r, 30));
    expect(calls).toEqual([g]);
  });
  test("retries a failed send on the next push", async () => {
    let n = 0;
    const s = createGridSender(async () => {
      n += 1;
      if (n === 1) throw new Error("no session");
    }, 1);
    s.push(g);
    await tick();
    s.push(g);
    await tick();
    expect(n).toBe(2);
  });
  test("reset forces a resend of the same grid", async () => {
    let n = 0;
    const s = createGridSender(async () => void (n += 1), 1);
    s.push(g);
    await tick();
    s.reset();
    s.push(g);
    await tick();
    expect(n).toBe(2);
  });
  test("cancel drops a pending send", async () => {
    let n = 0;
    const s = createGridSender(async () => void (n += 1), 5);
    s.push(g);
    s.cancel();
    await new Promise((r) => setTimeout(r, 20));
    expect(n).toBe(0);
  });
});

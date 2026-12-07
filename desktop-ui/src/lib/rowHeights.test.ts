import { describe, expect, it } from "bun:test";
import { ObservedRows, pruneHeights, RowHeightQueue, type ObserverLike } from "./rowHeights";

describe("RowHeightQueue", () => {
  it("does not queue a never-stored row measured at its estimate", () => {
    const q = new RowHeightQueue();
    expect(q.offer("r1", 24, new Map(), 24)).toBe(false);
    expect(q.size).toBe(0);
    expect(q.drainInto(new Map())).toBeNull();
  });

  it("queues a row whose stored height differs, even when it equals the estimate", () => {
    const q = new RowHeightQueue();
    expect(q.offer("r1", 24, new Map([["r1", 30]]), 24)).toBe(true);
    expect(q.drainInto(new Map([["r1", 30]]))).toEqual(new Map([["r1", 24]]));
  });

  it("asks for one flush per batch and skips a repeat of the pending value", () => {
    const q = new RowHeightQueue();
    expect(q.offer("r1", 40, new Map(), 24)).toBe(true);
    expect(q.offer("r2", 50, new Map(), 24)).toBe(false);
    expect(q.offer("r1", 40, new Map(), 24)).toBe(false);
    expect(q.size).toBe(2);
  });

  it("queues an unknown row with no estimate", () => {
    const q = new RowHeightQueue();
    expect(q.offer("x", 10, new Map(), undefined)).toBe(true);
  });
});

describe("pruneHeights", () => {
  it("returns null when nothing is stored or nothing is stale", () => {
    expect(pruneHeights(new Map(), [{ identity: "a" }])).toBeNull();
    expect(pruneHeights(new Map([["a", 1]]), [{ identity: "a" }])).toBeNull();
  });

  it("drops heights for rows no longer in the model", () => {
    expect(pruneHeights(new Map([["a", 1], ["b", 2]]), [{ identity: "a" }])).toEqual(new Map([["a", 1]]));
  });
});

function recorder() {
  const calls: string[] = [];
  const obs: ObserverLike<string> = {
    observe: (el) => calls.push(`+${el}`),
    unobserve: (el) => calls.push(`-${el}`),
  };
  return { obs, calls };
}

describe("ObservedRows", () => {
  it("observes only entering rows and unobserves leaving ones on a window shift", () => {
    const rows = new ObservedRows<string>();
    const { obs, calls } = recorder();
    rows.sync(obs, [["a", 24], ["b", 24], ["c", 24]], 0);
    calls.length = 0;
    const churn = rows.sync(obs, [["b", 24], ["c", 24], ["d", 24]], 0);
    expect(calls).toEqual(["+d", "-a"]);
    expect(churn).toEqual({ added: 1, removed: 1, refreshed: 0 });
  });

  it("does nothing when the rendered rows are unchanged", () => {
    const rows = new ObservedRows<string>();
    const { obs, calls } = recorder();
    rows.sync(obs, [["a", 24], ["b", 24]], 0);
    calls.length = 0;
    rows.sync(obs, [["a", 24], ["b", 24]], 0);
    expect(calls).toEqual([]);
  });

  it("re-observes a kept row whose estimate moved, so it is measured again", () => {
    const rows = new ObservedRows<string>();
    const { obs, calls } = recorder();
    rows.sync(obs, [["a", 24], ["b", 24]], 0);
    calls.length = 0;
    rows.sync(obs, [["a", 48], ["b", 24]], 0);
    expect(calls).toEqual(["-a", "+a"]);
  });

  it("re-observes every row after the stored heights were reset", () => {
    const rows = new ObservedRows<string>();
    const { obs, calls } = recorder();
    rows.sync(obs, [["a", 24], ["b", 24]], 0);
    calls.length = 0;
    rows.sync(obs, [["a", 24], ["b", 24]], 1);
    expect(calls).toEqual(["-a", "+a", "-b", "+b"]);
  });
});

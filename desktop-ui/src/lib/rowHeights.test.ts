import { describe, expect, it } from "bun:test";
import { ObservedRows, pruneHeights, RowHeightQueue, rowIdentities, type ObserverLike } from "./rowHeights";

describe("RowHeightQueue", () => {
  it("keeps stored entries that are not in the queue when it drains", () => {
    const q = new RowHeightQueue();
    const stored = new Map([["old1", 31], ["old2", 32]]);
    q.offer("fresh", 50, stored, 24);
    const next = q.drainInto(stored);
    expect(next).toEqual(new Map([["old1", 31], ["old2", 32], ["fresh", 50]]));
    expect(next).not.toBe(stored);
    expect(stored.size).toBe(2);
  });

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

  it("asks for a flush per queued change and skips a repeat of the pending value", () => {
    const q = new RowHeightQueue();
    expect(q.offer("r1", 40, new Map(), 24)).toBe(true);
    expect(q.offer("r2", 50, new Map(), 24)).toBe(true);
    expect(q.offer("r1", 40, new Map(), 24)).toBe(false);
    expect(q.size).toBe(2);
  });

  it("keeps the queued value when the pending value repeats", () => {
    const q = new RowHeightQueue();
    q.offer("r1", 40, new Map(), 24);
    expect(q.offer("r1", 40, new Map(), 24)).toBe(false);
    expect(q.drainInto(new Map())).toEqual(new Map([["r1", 40]]));
  });

  it("replaces a pending value when the row returns to its estimate", () => {
    const q = new RowHeightQueue();
    q.offer("r1", 40, new Map(), 24);
    q.offer("r1", 24, new Map(), 24);
    expect(q.drainInto(new Map())).toEqual(new Map([["r1", 24]]));
  });

  it("retakes measurements made during a drag once the drag ends", () => {
    const q = new RowHeightQueue();
    expect(q.offer("r1", 60, new Map(), 24, true)).toBe(false);
    expect(q.offer("r2", 70, new Map(), 24, false)).toBe(false);
    expect(q.size).toBe(2);
    expect(q.release()).toBe(true);
    expect(q.drainInto(new Map())).toEqual(new Map([["r1", 60], ["r2", 70]]));
    expect(q.offer("r3", 80, new Map(), 24)).toBe(true);
  });

  it("has nothing to release when no drag measurement was held", () => {
    expect(new RowHeightQueue().release()).toBe(false);
  });

  it("drops drained heights for rows that left the model", () => {
    const q = new RowHeightQueue();
    q.offer("gone", 40, new Map(), 24);
    expect(q.drainInto(new Map(), new Set(["kept"]))).toBeNull();
    expect(q.size).toBe(0);
    q.offer("gone", 40, new Map(), 24);
    q.offer("kept", 50, new Map(), 24);
    expect(q.drainInto(new Map([["kept", 30]]), new Set(["kept"]))).toEqual(new Map([["kept", 50]]));
  });

  it("queues an unknown row with no estimate", () => {
    const q = new RowHeightQueue();
    expect(q.offer("x", 10, new Map(), undefined)).toBe(true);
  });
});

describe("rowIdentities", () => {
  it("builds one set per rows array", () => {
    const rows = [{ identity: "a" }, { identity: "b" }];
    expect(rowIdentities(rows)).toBe(rowIdentities(rows));
    expect([...rowIdentities(rows)]).toEqual(["a", "b"]);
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

  it("re-observes every rendered row after clear", () => {
    const rows = new ObservedRows<string>();
    const { obs, calls } = recorder();
    rows.sync(obs, [["a", 24], ["b", 24]], 0);
    rows.clear();
    calls.length = 0;
    rows.sync(obs, [["a", 24], ["b", 24]], 0);
    expect(calls).toEqual(["+a", "+b"]);
  });
});

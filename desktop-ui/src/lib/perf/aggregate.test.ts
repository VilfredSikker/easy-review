import { describe, expect, it } from "bun:test";
import { p95, PerfAggregator } from "./aggregate";
import { RateLimiter } from "./rateLimit";

describe("PerfAggregator", () => {
  it("summarises count, total, max and p95 per kind, heaviest first", () => {
    const agg = new PerfAggregator(60_000);
    for (let i = 1; i <= 20; i += 1) agg.record("hover", i, 1000 + i);
    agg.record("scroll", 100, 1500);
    const rows = agg.summary(2000);
    expect(rows.map((r) => r.kind)).toEqual(["hover", "scroll"]);
    expect(rows[0]).toEqual({ kind: "hover", count: 20, timed: 20, total_ms: 210, max_ms: 20, p95_ms: 19 });
  });

  it("drops samples older than the window", () => {
    const agg = new PerfAggregator(1000);
    agg.record("a", 5, 0);
    agg.record("a", 7, 900);
    expect(agg.summary(1500)[0].count).toBe(1);
    expect(agg.summary(5000)).toEqual([]);
  });

  it("counts untimed marks without polluting the duration stats", () => {
    const agg = new PerfAggregator(60_000);
    agg.record("tick", null, 1);
    agg.record("tick", null, 2);
    agg.record("tick", 4, 3);
    expect(agg.summary(10)[0]).toEqual({ kind: "tick", count: 3, timed: 1, total_ms: 4, max_ms: 4, p95_ms: 4 });
  });

  it("keeps at most the cap of samples per kind", () => {
    const agg = new PerfAggregator(60_000, 10);
    for (let i = 0; i < 25; i += 1) agg.record("burst", 1, i);
    expect(agg.summary(30)[0].count).toBe(10);
  });

  it("p95 is the nearest rank", () => {
    expect(p95([])).toBe(0);
    expect(p95([3])).toBe(3);
    expect(p95(Array.from({ length: 100 }, (_, i) => i + 1))).toBe(95);
  });
});

describe("RateLimiter", () => {
  it("allows maxPerSec per key per second, then resets", () => {
    let now = 0;
    const limiter = new RateLimiter(() => now);
    const allowed = Array.from({ length: 5 }, () => limiter.allow("k", 3));
    expect(allowed).toEqual([true, true, true, false, false]);
    expect(limiter.allow("other", 3)).toBe(true);
    now = 1000;
    expect(limiter.allow("k", 3)).toBe(true);
  });
});

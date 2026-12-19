import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import type { RepoAnalytics } from "$lib/types";
import { analyticsView, depthLabel, flowLabel, formatDuration } from "./overviewAnalytics";

function data(over: Partial<RepoAnalytics> = {}): RepoAnalytics {
  return {
    reviews_by_flow: [],
    findings: { kept: 0, dismissed_wrong: 0, dismissed_intentional: 0, dismissed_does_not_matter: 0 },
    time_to_decide: { timed: 0, not_timed: 0, median_ms: null, p90_ms: null },
    dismissed_by_category: [],
    unreadable_buckets: 0,
    ...over,
  };
}

describe("analyticsView", () => {
  it("lists reviews by depth and flow", () => {
    const view = analyticsView(
      data({ reviews_by_flow: [{ depth: "standard", kind: "changes_only", reviews: 4 }] }),
    );
    expect(view?.flows).toEqual([{ depth: "Standard", kind: "Changes only", reviews: 4 }]);
    expect(depthLabel("deep")).toBe("Deep");
    expect(flowLabel("full_by_hand")).toBe("Full by hand");
    expect(depthLabel("custom")).toBe("custom");
  });

  it("keeps the kept count and each dismissed kind apart", () => {
    const view = analyticsView(
      data({
        findings: { kept: 3, dismissed_wrong: 2, dismissed_intentional: 1, dismissed_does_not_matter: 5 },
      }),
    );
    expect(view?.findings).toEqual([
      { label: "Kept", count: 3 },
      { label: "Dismissed: wrong", count: 2 },
      { label: "Dismissed: intentional", count: 1 },
      { label: "Dismissed: does not matter", count: 5 },
    ]);
  });

  it("shows median and p90 with the timed and not-timed counts", () => {
    const view = analyticsView(
      data({
        time_to_decide: { timed: 7, not_timed: 2, median_ms: 5 * 60_000, p90_ms: 3 * 3_600_000 },
      }),
    );
    expect(view?.time).toEqual({ median: "5m", p90: "3h", timed: 7, notTimed: 2 });
  });

  it("shows a missing median or p90 as a dash", () => {
    expect(analyticsView(data())?.time).toEqual({ median: "—", p90: "—", timed: 0, notTimed: 0 });
  });

  it("lists dismissed categories with dismissed and decided counts", () => {
    const view = analyticsView(
      data({ dismissed_by_category: [{ category: "security", dismissed: 2, decided: 3 }] }),
    );
    expect(view?.categories).toEqual([{ category: "security", dismissed: 2, decided: 3 }]);
  });

  it("carries the unreadable bucket count", () => {
    expect(analyticsView(data({ unreadable_buckets: 4 }))?.unreadable).toBe(4);
  });

  it("answers nothing before the resource arrives", () => {
    expect(analyticsView(null)).toBeNull();
  });
});

describe("formatDuration", () => {
  it("uses the compact units the rest of the page uses", () => {
    expect(formatDuration(0)).toBe("0s");
    expect(formatDuration(45_000)).toBe("45s");
    expect(formatDuration(5 * 60_000)).toBe("5m");
    expect(formatDuration(3 * 3_600_000)).toBe("3h");
    expect(formatDuration(2 * 86_400_000)).toBe("2d");
  });
});

const read = (name: string) => readFileSync(join(dirname(fileURLToPath(import.meta.url)), name), "utf8");

describe("OverviewAnalytics", () => {
  it("shows the unreadable bucket count and every metric group", () => {
    const src = read("OverviewAnalytics.svelte");
    expect(src).toContain('data-testid="analytics-unreadable"');
    expect(src).toContain("Reviews by flow");
    expect(src).toContain("Findings");
    expect(src).toContain("Time to decide");
    expect(src).toContain("Top dismissed categories");
    expect(src).toContain("Not timed");
  });

  it("uses theme tokens and never a new hex color", () => {
    const src = read("OverviewAnalytics.svelte");
    expect(src).not.toMatch(/#[0-9a-fA-F]{6}\b/);
    expect(src).toContain("text-fg-3");
    expect(src).toContain("border-hairline");
  });
});

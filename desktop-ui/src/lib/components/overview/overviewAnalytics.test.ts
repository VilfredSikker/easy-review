import { describe, expect, it } from "bun:test";
import type { RepoAnalytics } from "$lib/types";
import { analyticsView, depthLabel, flowLabel, formatDuration } from "./overviewAnalytics";

function data(over: Partial<RepoAnalytics> = {}): RepoAnalytics {
  return {
    reviews_by_flow: [],
    reviews_by_depth: [],
    by_kind: [],
    findings: { kept: 0, dismissed_wrong: 0, dismissed_intentional: 0, dismissed_does_not_matter: 0 },
    time_to_decide: { timed: 0, not_timed: 0, median_ms: null, p90_ms: null },
    dismissed_by_category: [],
    unreadable_buckets: 0,
    memory_helping: {
      proposals_kept: 0,
      proposals_rejected: 0,
      reviews_recorded: 0,
      reviews_with_memory: 0,
      reviews_with_out_of_date_doc: 0,
    },
    by_part: [],
    ...over,
  };
}

describe("analyticsView", () => {
  it("lists each flow with its shares, time to decide and wall time", () => {
    const view = analyticsView(
      data({
        reviews_by_flow: [
          { flow: "default", reviews: 4, findings: 8, kept: 2, dismissed: 6, median_ms: 6 * 60_000, wall_ms: 3 * 3_600_000 },
          { flow: "deep", reviews: 1, findings: 0, kept: 0, dismissed: 0, median_ms: null, wall_ms: null },
        ],
      }),
    );
    expect(view?.flows).toEqual([
      { flow: "Default", reviews: 4, findings: 8, kept: "25%", dismissed: "75%", timeToDecide: "6m", wallTime: "3h" },
      { flow: "Deep", reviews: 1, findings: 0, kept: "—", dismissed: "—", timeToDecide: "—", wallTime: "—" },
    ]);
    expect(flowLabel("custom")).toBe("custom");
  });

  it("lists reviews by depth", () => {
    const view = analyticsView(data({ reviews_by_depth: [{ depth: "standard", reviews: 4 }] }));
    expect(view?.depths).toEqual([{ depth: "Standard", reviews: 4 }]);
    expect(depthLabel("deep")).toBe("Deep");
    expect(depthLabel("custom")).toBe("custom");
  });

  it("shows each kind with the written reason, else the dismissal kind", () => {
    const row = { raised: 4, kept: 1, dismissed: 3 };
    const view = analyticsView(
      data({
        by_kind: [
          { ...row, category: "tests", top_reason: "Formatter owns this", top_dismissal: "wrong" },
          { ...row, category: "style", top_reason: null, top_dismissal: "does_not_matter" },
          { ...row, category: "security", top_reason: null, top_dismissal: null },
        ],
      }),
    );
    expect(view?.kinds.map((kind) => [kind.kept, kind.reason])).toEqual([
      ["25%", "Formatter owns this"],
      ["25%", "Does not matter"],
      ["25%", "—"],
    ]);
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

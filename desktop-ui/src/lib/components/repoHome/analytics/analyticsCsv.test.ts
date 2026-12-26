import { describe, expect, it } from "bun:test";
import { analyticsView } from "$lib/components/overview/overviewAnalytics";
import type { RepoAnalytics } from "$lib/types";
import { analyticsCsv, csvFileName } from "./analyticsCsv";
import { rangeOf } from "./analyticsRange";

const ledger: RepoAnalytics = {
  reviews_by_flow: [
    { flow: "default", reviews: 4, findings: 8, kept: 2, dismissed: 6, median_ms: 6 * 60_000, wall_ms: 3 * 3_600_000 },
  ],
  reviews_by_depth: [{ depth: "standard", reviews: 4 }],
  by_kind: [
    { category: "tests", raised: 4, kept: 1, dismissed: 3, top_reason: 'Formatter owns this, "really"', top_dismissal: "wrong" },
    { category: "=cmd()", raised: 1, kept: 0, dismissed: 1, top_reason: null, top_dismissal: null },
  ],
  findings: { kept: 3, dismissed_wrong: 2, dismissed_intentional: 1, dismissed_does_not_matter: 5 },
  time_to_decide: { timed: 7, not_timed: 2, median_ms: 5 * 60_000, p90_ms: null },
  dismissed_by_category: [{ category: "tests", dismissed: 3, decided: 4 }],
  unreadable_buckets: 0,
  memory_helping: {
    proposals_kept: 14,
    proposals_rejected: 6,
    reviews_recorded: 30,
    reviews_with_memory: 22,
    reviews_with_out_of_date_doc: 5,
  },
  by_part: [{ part: "store", label: "ledger-store", prs: 7, findings: 10, kept: 7, dismissed: 3 }],
};

const view = analyticsView(ledger)!;

describe("analyticsCsv", () => {
  it("writes every section the page shows", () => {
    expect(analyticsCsv(view, { repo: "northwind/ledger", days: "30" }).split("\r\n")).toEqual([
      "Repo analytics",
      "Repository,Range in days",
      "northwind/ledger,30",
      "",
      "By flow",
      "Flow,Reviews,Findings,Kept,Dismissed,Time to decide,Wall time",
      "Default,4,8,25%,75%,6m,3h",
      "",
      "By kind of finding",
      "Kind of finding,Raised,Kept,Top dismissal reason",
      'tests,4,25%,"Formatter owns this, ""really"""',
      "'=cmd(),1,0%,—",
      "",
      "By part",
      "Part,PRs,Findings,Kept,Dismissed",
      "ledger-store,7,10,70%,30%",
      "",
      "Is memory helping?",
      "Measure,Value",
      "Reviews that used a memory entry,22 of 30",
      "Reviews that read an out-of-date doc,5 of 30",
      "Proposals kept / rejected,14 / 6",
      "",
      "How findings ended",
      "Decision,Count",
      "Kept,3",
      "Dismissed: wrong,2",
      "Dismissed: intentional,1",
      "Dismissed: does not matter,5",
      "",
      "Reviews by depth",
      "Depth,Reviews",
      "Standard,4",
      "",
      "Most often dismissed",
      "Category,Dismissed,Decided",
      "tests,3,4",
      "",
    ]);
  });

  it("names the file after the repository and range", () => {
    expect(csvFileName("northwind/ledger", "7")).toBe("northwind-ledger-analytics-7d.csv");
  });
});

describe("analytics page model", () => {
  it("reads the range from the URL and falls back to 30", () => {
    expect([rangeOf("7"), rangeOf("90"), rangeOf(null), rangeOf("365")]).toEqual(["7", "90", "30", "30"]);
  });

  it("shows memory shares as unknown before any review is recorded", () => {
    const empty = analyticsView({ ...ledger, memory_helping: { ...ledger.memory_helping, reviews_recorded: 0 } });
    expect(empty?.memory.map((row) => row.value)).toEqual(["—", "—", "14 / 6"]);
  });
});

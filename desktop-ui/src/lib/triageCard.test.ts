import { describe, expect, it } from "bun:test";
import {
  basename,
  evidencedGuard,
  filesPreview,
  followUpFor,
  hasReachDetail,
  previewLine,
  priorityDotClass,
  priorityFiles,
  reachPreview,
  reviewedBy,
  reviewedNext,
  summaryPills,
  takeaways,
  triageFreshness,
  verdictLabel,
} from "./triageCard";
import type { PeopleNeededView, TriageReviewUpdate, TriageView } from "./pageTypes";

function makeTriage(overrides: Partial<TriageView> = {}): TriageView {
  return {
    fresh: true,
    first_impression: "",
    verdict_primary: "general",
    experts: [],
    rationale: "",
    confidence: "",
    priority_files: [],
    files_changed: 0,
    approx_risk: "",
    domains: [],
    sensitive: [],
    ...overrides,
  };
}

describe("verdictLabel", () => {
  it("names the known verdicts and passes an unknown one through", () => {
    expect(verdictLabel("general")).toBe("General review");
    expect(verdictLabel("skip")).toBe("Skip deep review");
    expect(verdictLabel("something-new")).toBe("something-new");
  });
});

describe("evidencedGuard", () => {
  it("returns the guard only with evidence (ADR 0039)", () => {
    const guard = { kind: "feature_flag", name: "x", evidence: "src/a.ts:1" };
    expect(evidencedGuard(makeTriage({ guard }))).toEqual(guard);
    expect(evidencedGuard(makeTriage({ guard: { ...guard, evidence: "" } }))).toBeNull();
    expect(evidencedGuard(makeTriage({ guard: null }))).toBeNull();
    expect(evidencedGuard(makeTriage())).toBeNull();
  });
});

describe("summaryPills", () => {
  it("orders the pills risk, reach, guard, confidence, size", () => {
    const pills = summaryPills(
      makeTriage({
        approx_risk: "medium",
        reach: "broad",
        guard: { kind: "feature_flag", name: "reportsPage", evidence: "src/+layout.svelte:182" },
        confidence: "medium",
        files_changed: 17,
      }),
    );
    expect(pills.map((p) => p.label)).toEqual([
      "medium risk",
      "broad reach",
      "guarded",
      "medium confidence",
      "17 files",
    ]);
    expect(pills.map((p) => p.tone)).toEqual([
      "risk-med",
      "warning",
      "success",
      "neutral",
      "neutral",
    ]);
    // The guard's evidence is one hover away, since the pill is one word.
    expect(pills[2]?.title).toBe("feature_flag reportsPage · src/+layout.svelte:182");
  });

  it("puts the people needed pill first, with its reasons on hover", () => {
    const pills = summaryPills(
      makeTriage({
        approx_risk: "medium",
        reach: "broad",
        files_changed: 3,
        people_needed: {
          level: "two",
          reasons: ["medium risk", "bob is not a trusted author"],
          paths_checked: true,
        },
      }),
    );
    expect(pills.map((p) => p.label)).toEqual(["2 people", "medium risk", "broad reach", "3 files"]);
    expect(pills[0]).toEqual({
      label: "2 people",
      tone: "warning",
      title: "People needed\nmedium risk\nbob is not a trusted author",
    });
  });

  it("names each people needed level, unknown included", () => {
    const pill = (level: PeopleNeededView["level"]) =>
      summaryPills(makeTriage({ people_needed: { level, reasons: [], paths_checked: true } }))[0];
    expect(pill("none")).toMatchObject({ label: "no person", tone: "success" });
    expect(pill("one")).toMatchObject({ label: "1 person", tone: "neutral" });
    expect(pill("unknown")).toMatchObject({ label: "people unknown", tone: "neutral" });
  });

  it("leaves out what the triage did not record", () => {
    expect(summaryPills(makeTriage())).toEqual([]);
    // Triage from before reach existed carries no reach block.
    expect(summaryPills(makeTriage({ reach: "unknown", files_changed: 2 }))).toEqual([
      { label: "2 files", tone: "neutral" },
    ]);
  });

  it("drops a guard claim without evidence", () => {
    const pills = summaryPills(
      makeTriage({ reach: "isolated", guard: { kind: "feature_flag", name: "x", evidence: "" } }),
    );
    expect(pills.map((p) => p.label)).toEqual(["isolated reach"]);
    expect(pills[0]?.tone).toBe("success");
  });

  it("colours risk by level and reads info or an unknown level as neutral", () => {
    expect(summaryPills(makeTriage({ approx_risk: "high" }))[0]?.tone).toBe("risk-high");
    expect(summaryPills(makeTriage({ approx_risk: "low" }))[0]?.tone).toBe("risk-low");
    const info = summaryPills(makeTriage({ approx_risk: "info" }))[0];
    expect(info).toEqual({
      label: "info risk",
      tone: "neutral",
      title: "Approximate risk of the whole diff",
    });
  });

  it("counts files in the singular for one", () => {
    expect(summaryPills(makeTriage({ files_changed: 1 }))[0]?.label).toBe("1 file");
  });

  it("reads contained reach as the neutral norm", () => {
    expect(summaryPills(makeTriage({ reach: "contained" }))[0]).toMatchObject({
      label: "contained reach",
      tone: "neutral",
    });
  });

  it("shows only evidenced sensitivity reasons in the warning pill tooltip", () => {
    expect(summaryPills(makeTriage({ sensitive: [
      { kind: "authorization", evidence: "src/auth.rs:12", note: "Permission check" },
      { kind: "secret", evidence: "  ", note: "No citation" },
    ] }))).toEqual([
      { label: "sensitive", tone: "warning", title: "authorization · src/auth.rs:12" },
    ]);
  });
});

describe("followUpFor", () => {
  it("runs the full review for a general verdict", () => {
    expect(followUpFor(makeTriage(), "branch")).toEqual({
      kind: "command",
      command: "run_ai_review",
      args: { scope: "branch" },
    });
  });

  it("runs a scoped review with each expert prefixed, and security when none is named", () => {
    expect(
      followUpFor(makeTriage({ verdict_primary: "expert", experts: ["security", "reliability"] }), "s"),
    ).toEqual({
      kind: "command",
      command: "run_ai_scoped_review",
      args: { scope: "s", paths: [], reviewerKinds: ["expert:security", "expert:reliability"] },
    });
    expect(followUpFor(makeTriage({ verdict_primary: "expert" }), "s")).toEqual({
      kind: "command",
      command: "run_ai_scoped_review",
      args: { scope: "s", paths: [], reviewerKinds: ["expert:security"] },
    });
  });

  it("runs the professor review without a focus prompt", () => {
    expect(followUpFor(makeTriage({ verdict_primary: "professor" }), "s")).toEqual({
      kind: "command",
      command: "run_ai_professor_review",
      args: { scope: "s", focusPrompt: null },
    });
  });

  it("opens the launcher for an arena verdict and does nothing for skip or unknown", () => {
    expect(followUpFor(makeTriage({ verdict_primary: "arena" }), "s")).toEqual({ kind: "arena" });
    expect(followUpFor(makeTriage({ verdict_primary: "skip" }), "s")).toBeNull();
    expect(followUpFor(makeTriage({ verdict_primary: "new-kind" }), "s")).toBeNull();
  });
});

describe("hasReachDetail", () => {
  it("is false for unknown reach, and for a known reach with nothing to say", () => {
    expect(hasReachDetail(makeTriage())).toBe(false);
    expect(hasReachDetail(makeTriage({ reach: "contained", reach_reason: "", touch_points: [] }))).toBe(false);
    expect(
      hasReachDetail(
        makeTriage({ reach: "contained", guard: { kind: "feature_flag", name: "x", evidence: "" } }),
      ),
    ).toBe(false);
  });

  it("is true with a reason, a touch point, or an evidenced guard", () => {
    expect(hasReachDetail(makeTriage({ reach: "broad", reach_reason: "Edits the router." }))).toBe(true);
    expect(hasReachDetail(makeTriage({ reach: "broad", touch_points: ["src/router.ts:4"] }))).toBe(true);
    expect(
      hasReachDetail(
        makeTriage({ reach: "isolated", guard: { kind: "feature_flag", name: "x", evidence: "src/a.ts:1" } }),
      ),
    ).toBe(true);
  });
});

describe("reachPreview", () => {
  it("uses the reason, then the first touch point, then nothing", () => {
    expect(reachPreview(makeTriage({ reach_reason: "**Broad**: edits the router.", touch_points: ["t"] }))).toBe(
      "Broad: edits the router.",
    );
    expect(reachPreview(makeTriage({ touch_points: ["src/router.ts:4 — new route"] }))).toBe(
      "src/router.ts:4 — new route",
    );
    expect(reachPreview(makeTriage())).toBe("");
  });
});

describe("previewLine", () => {
  it("takes the first non-empty line with its markup stripped", () => {
    const text = "\n## Gut feel\n\nThe **SQL** and `tests` look [careful](x). Fix `</output>` first.";
    expect(previewLine(text)).toBe("Gut feel");
    expect(previewLine("- The **SQL** and `tests` look [careful](x).")).toBe(
      "The SQL and tests look careful.",
    );
  });

  it("keeps the text of a code span verbatim, stars included", () => {
    expect(previewLine("Matches `src/**/*.ts` only.")).toBe("Matches src/**/*.ts only.");
    expect(previewLine("Adds `get_report_overview` with grants.")).toBe(
      "Adds get_report_overview with grants.",
    );
  });

  it("strips block quotes and numbered lists, and shows an image by its alt text", () => {
    expect(previewLine("> quoted **bold**")).toBe("quoted bold");
    expect(previewLine("1. first `a*b`")).toBe("first a*b");
    expect(previewLine("![diagram](x.png) next")).toBe("diagram next");
  });

  it("skips rules and fences, which carry no words", () => {
    expect(previewLine("---\n\nReal line")).toBe("Real line");
    expect(previewLine("* * *\nAfter the rule")).toBe("After the rule");
    expect(previewLine("```ts\nconst x = 1;\n```")).toBe("const x = 1;");
  });

  it("is empty for an empty text", () => {
    expect(previewLine("")).toBe("");
    expect(previewLine("\n\n")).toBe("");
  });
});

describe("filesPreview", () => {
  it("names the top file and why", () => {
    expect(
      filesPreview([
        { path: "packages/ui/src/routes/+page.svelte", reason: "Stray closing tag.", risk: "high" },
        { path: "other.ts", reason: "", risk: "low" },
      ]),
    ).toBe("+page.svelte · Stray closing tag.");
  });

  it("falls back to the path alone, and to nothing", () => {
    expect(filesPreview([{ path: "src/a.ts", reason: "", risk: "low" }])).toBe("src/a.ts");
    expect(filesPreview([])).toBe("");
  });
});

describe("basename", () => {
  it("drops the directory", () => {
    expect(basename("a/b/c.ts")).toBe("c.ts");
    expect(basename("c.ts")).toBe("c.ts");
  });
});

describe("priorityDotClass", () => {
  it("maps the three levels and mutes the rest", () => {
    expect(priorityDotClass("high")).toBe("bg-risk-high");
    expect(priorityDotClass("medium")).toBe("bg-risk-med");
    expect(priorityDotClass("low")).toBe("bg-risk-low");
    expect(priorityDotClass("info")).toBe("bg-muted");
    expect(priorityDotClass("")).toBe("bg-muted");
  });
});

describe("takeaways", () => {
  it("always ends with Sensitive, dim when nothing is evidenced", () => {
    const rows = takeaways(makeTriage());
    expect(rows).toEqual([{ key: "sensitive", label: "Sensitive", text: "Nothing evidenced", empty: true }]);
  });

  it("reads reach, touch points and an evidenced guard from existing fields", () => {
    const rows = takeaways(
      makeTriage({
        reach: "contained",
        reach_reason: "Only deploy-db reads these names.",
        touch_points: ["a.ts", "b.ts", "c.ts", "d.ts"],
        guard: { kind: "check", name: "strict", evidence: "schema.sql:24558" },
        sensitive: [{ kind: "auth", evidence: "token check", note: "" }],
      }),
    );
    expect(rows.map((r) => r.key)).toEqual(["reach", "touch", "guard", "sensitive"]);
    expect(rows[1].code).toBe("a.ts  b.ts  c.ts");
    expect(rows[2]).toMatchObject({ text: "check strict", code: "schema.sql:24558" });
    expect(rows[3]).toMatchObject({ text: "auth", code: "token check" });
  });

  it("drops a guard with no evidence and a reach with no reason", () => {
    const rows = takeaways(
      makeTriage({ reach: "broad", guard: { kind: "check", name: "", evidence: "" } }),
    );
    expect(rows.map((r) => r.key)).toEqual(["sensitive"]);
  });
});

describe("triageFreshness", () => {
  const now = Date.parse("2026-01-01T12:00:00Z");

  it("reads fresh with its age", () => {
    const f = triageFreshness(makeTriage({ created_at: "2026-01-01T11:58:00Z" }), null, now);
    expect(f).toEqual({ stale: false, text: "fresh · 2 min ago" });
  });

  it("reads plain fresh when the sidecar has no time", () => {
    expect(triageFreshness(makeTriage(), null, now).text).toBe("fresh");
  });

  it("names the built-from commit when the triage is fresh but origin moved", () => {
    const f = triageFreshness(
      makeTriage({ created_at: "2026-01-01T11:58:00Z" }),
      { built_from_oid: "7be0d14aabbccdd" },
      now,
    );
    expect(f).toEqual({ stale: true, text: "stale · built from 7be0d14" });
  });

  it("labels a mismatched triage's hash as a diff, never as the built-from commit", () => {
    const f = triageFreshness(
      makeTriage({ fresh: false, diff_hash: "3c9a1f7e5b" }),
      { built_from_oid: "7be0d14aabbccdd" },
      now,
    );
    expect(f).toEqual({ stale: true, text: "stale · diff 3c9a1f7" });
    expect(triageFreshness(makeTriage({ fresh: false, diff_hash: "3c9a1f7e5b" }), null, now).text).toBe(
      "stale · diff 3c9a1f7",
    );
  });

  it("reads plain stale when a mismatched triage has no diff hash", () => {
    expect(triageFreshness(makeTriage({ fresh: false }), undefined, now).text).toBe("stale");
    expect(
      triageFreshness(makeTriage({ fresh: false }), { built_from_oid: "7be0d14aabbccdd" }, now).text,
    ).toBe("stale");
  });
});

describe("review update", () => {
  const update = (o: Partial<TriageReviewUpdate> = {}): TriageReviewUpdate => ({
    approx_risk: "high",
    next: "fix",
    high: 2,
    med: 1,
    low: 0,
    reviewed_by: ["General", "Security"],
    priority_files: [{ path: "b.rs", reason: "found", risk: "high" }],
    created_at: "",
    ...o,
  });

  it("leaves triage's own call alone until a review exists", () => {
    const t = makeTriage({ approx_risk: "low", priority_files: [{ path: "a.rs", reason: "", risk: "low" }] });
    expect(reviewedNext(t)).toBeNull();
    expect(priorityFiles(t)).toEqual(t.priority_files);
    expect(summaryPills(t)[0]?.label).toBe("low risk");
  });

  it("says what to do next from the review's findings", () => {
    expect(reviewedNext(makeTriage({ review_update: update() }))).toBe("Fix 2 high findings");
    expect(reviewedNext(makeTriage({ review_update: update({ next: "check", high: 0, med: 1 }) }))).toBe(
      "Check 1 medium finding",
    );
    expect(reviewedNext(makeTriage({ review_update: update({ next: "done" }) }))).toBe(
      "Nothing flagged — read the diff",
    );
    expect(reviewedBy(makeTriage({ review_update: update() }))).toBe("Updated by review · General, Security");
  });

  it("swaps in the review's risk and priority files", () => {
    const t = makeTriage({ approx_risk: "low", review_update: update({ approx_risk: "med" }) });
    const risk = summaryPills(t)[0];
    expect(risk?.label).toBe("medium risk");
    expect(risk?.tone).toBe("risk-med");
    expect(risk?.title).toContain("triage estimated low");
    expect(priorityFiles(t)[0]?.path).toBe("b.rs");
    expect(priorityDotClass("med")).toBe("bg-risk-med");
  });
});

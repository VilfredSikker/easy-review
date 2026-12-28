import { describe, expect, it } from "vitest";
import type { FlatFinding, ThreadView } from "$lib/pageTypes";
import { DEFAULT_COMMENT_VISIBILITY } from "$lib/commentVisibility";
import {
  arbiterSummary,
  notPostedSummary,
  recurringSummary,
  roundSummary,
  stepBackView,
  clip,
  findingLens,
  findingLocation,
  findingsPanelView,
  openFindingsLabel,
  showEscalationDetails,
  scopeToReviewer,
  showReviewerPicker,
  toggleSeverity,
} from "./findingsPanel";
import {
  byKind,
  byStatus,
  commentRows,
  kindCounts,
  lineRange,
  loadKindFilter,
  panelThreads,
  quickCopyOpts,
  replyTally,
  STATUS_EMPTY,
  statusCounts,
  STATUS_FILTERS,
  threadAudience,
  threadExcerpt,
  threadStatus,
  COMMENTS_KIND_KEY,
} from "./commentsPanel";
import {
  actionLabel,
  deleteKey,
  deleteLabel,
  detachedCount,
  detachedReason,
  detachedRows,
  detachedTabLabel,
  pressDelete,
} from "./detachedSection";
import { panelTabCounts } from "./tabCounts";
import { emptyFindingsStatus } from "./findingsPanel";
import type { DetachedItem } from "$lib/types";
import { findingPlaceTags } from "$lib/diffAnnotations";
import { groupRiskRows, riskRows, tierCounts, tierHeading, unreviewedHigh } from "$lib/risksPanel";
import { migrateLegacyStoredTab, migrateRightPanelTab, isSecondaryTab } from "$lib/rightPanelTabs";

function finding(over: Partial<FlatFinding>): FlatFinding {
  return {
    id: "f",
    file: "src/a.ts",
    line: 1,
    hunk_index: 0,
    place: "original",
    original_line: 1,
    earlier_review: false,
    severity: "med",
    confidence: "confirmed",
    lens_category: "general · correctness",
    resolved: false,
    expert_label: null,
    agent_label: "General",
    raised_by: ["general"],
    providers: [],
    security_stage: false,
    pre_existing: false,
    mark: null,
    title: "t",
    message_markdown: "",
    promoted_to: null,
    thread_id: null,
    ...over,
  };
}

function thread(over: Partial<ThreadView>): ThreadView {
  return {
    id: "t",
    kind: "comment",
    file: "src/a.ts",
    line: 1,
    source: "local",
    stale: false,
    detached: false,
    unverified: false,
    changed_since: false,
    resolved: false,
    root: { id: "r", author: "ann", kind: "human", timestamp: "", body_markdown: "hi" },
    replies: [],
    promoted_to: null,
    ...over,
  };
}

class MemoryStorage {
  private map = new Map<string, string>();
  getItem(k: string) {
    return this.map.get(k) ?? null;
  }
  setItem(k: string, v: string) {
    this.map.set(k, v);
  }
  removeItem(k: string) {
    this.map.delete(k);
  }
}

describe("right panel tabs", () => {
  it("maps the retired tab names onto the tabs that hold their content", () => {
    expect(migrateRightPanelTab("review")).toBe("findings");
    expect(migrateRightPanelTab("notes")).toBe("comments");
    expect(migrateRightPanelTab("context")).toBe("diagrams");
    expect(migrateRightPanelTab("diagrams")).toBe("diagrams");
    expect(migrateRightPanelTab("branch")).toBe("branch");
    expect(migrateRightPanelTab("bogus")).toBe("findings");
    expect(migrateRightPanelTab(null)).toBe("findings");
  });

  it("opens a stored four-tab default on Findings", () => {
    expect(migrateLegacyStoredTab("branch")).toBe("findings");
    expect(migrateLegacyStoredTab("notes")).toBe("comments");
  });

  it("knows which tabs live behind More", () => {
    expect(isSecondaryTab("branch")).toBe(true);
    expect(isSecondaryTab("diagrams")).toBe(false);
    expect(isSecondaryTab("risks")).toBe(false);
  });
});

describe("openFindingsLabel", () => {
  const open = (must_fix: number, nits: number, pre_existing: number, all_answered = false) => ({
    must_fix,
    nits,
    pre_existing,
    all_answered,
  });

  it("matches the TUI's span", () => {
    expect(openFindingsLabel(open(0, 0, 0, true))).toBe("✓ answered");
    expect(openFindingsLabel(open(2, 0, 0))).toBe("2 open");
    expect(openFindingsLabel(open(2, 1, 0))).toBe("2 open +1 nit");
    expect(openFindingsLabel(open(0, 3, 0))).toBe("0 open +3 nits");
    expect(openFindingsLabel(open(1, 2, 1))).toBe("1 open +2 nits +1 pre-existing");
  });
});

describe("findingsPanelView", () => {
  it("closes escalation details when the verdict changes", () => {
    const escalated = finding({ id: "e", arbiter_verdict: "escalated" });
    expect(showEscalationDetails(escalated, "e")).toBe(true);
    expect(showEscalationDetails({ ...escalated, arbiter_verdict: "kept" }, "e")).toBe(false);
    expect(showEscalationDetails(escalated, "other")).toBe(false);
  });
  const open = [
    finding({ id: "a", severity: "low", file: "z.ts" }),
    finding({ id: "b", severity: "high", confidence: "tentative" }),
    finding({ id: "c", severity: "high", confidence: "informational" }),
    finding({ id: "d", severity: "med", file: "b.ts" }),
  ];
  const resolved = [finding({ id: "r", severity: "high", resolved: true })];

  it("orders by severity then trust, counting open findings before any filter", () => {
    const v = findingsPanelView(open, resolved, { severity: "all", minTrust: "informational", showResolved: false });
    expect(v.rows.map((f) => f.id)).toEqual(["b", "c", "d", "a"]);
    expect(v.counts).toEqual({ high: 2, med: 1, low: 1 });
    expect(v.openCount).toBe(4);
    expect(v.fileCount).toBe(3);
    expect(v.resolvedCount).toBe(1);
    expect(v.gatedCount).toBe(0);
  });

  it("counts what the gate holds back within the tile filter", () => {
    const v = findingsPanelView(open, resolved, { severity: "high", minTrust: "tentative", showResolved: false });
    expect(v.rows.map((f) => f.id)).toEqual(["b"]);
    expect(v.gatedCount).toBe(1);
  });

  it("keeps escalated findings visible even when confidence is below the gate", () => {
    const escalated = { ...finding({ id: "e", confidence: "informational", line: null }), arbiter_verdict: "escalated" as const };
    const ordinary = finding({ id: "i", confidence: "informational" });
    const v = findingsPanelView([escalated, ordinary], [], { severity: "all", minTrust: "confirmed", showResolved: false });
    expect(v.rows.map((f) => f.id)).toEqual(["e"]);
    expect(v.gatedCount).toBe(1);
  });

  it("draws pre-existing findings apart, keeps security ones in place, and counts them all", () => {
    const rows = [
      finding({ id: "old", severity: "high", pre_existing: true }),
      finding({ id: "own", severity: "med" }),
      finding({ id: "old-security", severity: "low", pre_existing: true, security_stage: true }),
      finding({ id: "old-low", severity: "low", pre_existing: true }),
    ];
    const v = findingsPanelView(rows, [], { severity: "all", minTrust: "informational", showResolved: false });
    expect(v.rows.map((f) => f.id)).toEqual(["old", "own", "old-security", "old-low"]);
    expect(v.ownRows.map((f) => f.id)).toEqual(["own", "old-security"]);
    expect(v.preExistingRows.map((f) => f.id)).toEqual(["old", "old-low"]);
    expect(v.counts).toEqual({ high: 1, med: 1, low: 2 });
    expect(v.openCount).toBe(4);
  });

  it("sinks resolved rows below every open one when shown", () => {
    const v = findingsPanelView(open, resolved, { severity: "high", minTrust: "informational", showResolved: true });
    expect(v.rows.map((f) => f.id)).toEqual(["b", "c", "r"]);
  });

  it("toggles a tile off when clicked again", () => {
    expect(toggleSeverity("all", "high")).toBe("high");
    expect(toggleSeverity("high", "high")).toBe("all");
    expect(toggleSeverity("high", "low")).toBe("low");
  });

  it("formats the row's location and lens", () => {
    expect(findingLocation("short.ts", 12)).toBe("short.ts:12");
    expect(findingLocation("a-very-long-file-name-indeed.ts", null)).toBe("a-very-long-file-name-…");
    expect(clip("abc", 5)).toBe("abc");
    expect(findingLens(finding({ lens_category: "security · injection" }))).toBe("injection");
    expect(findingLens(finding({ lens_category: "", raised_by: ["general", "security"] }))).toBe("security");
  });

  it("summarises arbiter rulings, or says nothing", () => {
    expect(arbiterSummary({ arbiter_dropped: 2, arbiter_merged: 0, arbiter_regraded: 1 })).toBe(
      "2 dropped, 1 regraded by arbiter",
    );
    expect(arbiterSummary({ arbiter_dropped: 0, arbiter_merged: 0, arbiter_regraded: 0 })).toBeNull();
  });

  it("counts findings found and not posted, and recurring ones apart", () => {
    expect(notPostedSummary({ not_posted: 3 })).toBe("3 found and not posted");
    expect(notPostedSummary({ not_posted: 0 })).toBeNull();
    expect(recurringSummary({ recurring: 1 })).toBe("1 recurring");
    expect(recurringSummary({ recurring: 0 })).toBeNull();
  });

  it("reads the latest review round as one line", () => {
    const round = { n: 2, kind: "full_by_hand", depth: "standard", passed: false, blocking_open: 1, not_posted: 3 };
    expect(roundSummary(round)).toBe("Round 2 · full, by hand · 1 important open · 3 found and not posted");
    expect(roundSummary({ ...round, n: 3, kind: "changes_only", passed: true, not_posted: 0 })).toBe(
      "Round 3 · changes only · passed",
    );
    expect(roundSummary(null)).toBeNull();
    expect(roundSummary(undefined)).toBeNull();
  });

  it("lists the step-back card's repeated patterns", () => {
    const view = stepBackView({ after_round: 3, patterns: ["unchecked index", "leaked handle"], created_at: "t" });
    expect(view.title).toBe("Step back");
    expect(view.body).toContain("after round 3");
    expect(view.patterns).toEqual(["unchecked index", "leaked handle"]);
    expect(view.action).toBe("Review everything again");
  });
});

describe("reviewer scope", () => {
  const general = finding({ id: "g", agent_label: "General", raised_by: ["general"] });
  const security = finding({ id: "s", agent_label: "Security", expert_label: "Security", raised_by: ["expert:security"] });
  const resolvedSec = finding({ id: "rs", agent_label: "Security", raised_by: ["expert:security"], resolved: true });
  const ai = { findings: [general, security], resolved_findings: [resolvedSec], agent_summaries: { Testing: "ok" } };

  it("filters open and resolved rows the way the diff does", () => {
    const scope = scopeToReviewer(ai, "Security");
    expect(scope.open.map((f) => f.id)).toEqual(["s"]);
    expect(scope.resolved.map((f) => f.id)).toEqual(["rs"]);
    expect(scopeToReviewer(ai, "all").open).toHaveLength(2);
  });

  it("offers every reviewer, including summary-only ones", () => {
    expect(scopeToReviewer(ai, "all").labels).toEqual(["General", "Security", "Testing"]);
    expect(scopeToReviewer(null, "all")).toEqual({ open: [], resolved: [], labels: [] });
  });

  it("shows the picker for a choice or a filter that hides rows", () => {
    expect(showReviewerPicker(["General", "Security"], "all")).toBe(true);
    expect(showReviewerPicker(["General"], "General")).toBe(false);
    expect(showReviewerPicker(["General"], "all")).toBe(false);
    expect(showReviewerPicker(["General"], "Security")).toBe(true);
  });
});

describe("comments panel", () => {
  const threads = [
    thread({ id: "1", kind: "note", file: "b.ts", line: 4 }),
    thread({ id: "2", kind: "comment", file: "a.ts", line: 9, resolved: true }),
    thread({ id: "3", kind: "question", file: "a.ts", line: 2 }),
    thread({ id: "4", kind: "comment", file: "zz.ts", line: 1 }),
  ];

  it("sorts unresolved first, then diff file order, then line", () => {
    expect(commentRows(threads, "all", ["a.ts", "b.ts"]).map((t) => t.id)).toEqual(["3", "1", "4", "2"]);
    expect(commentRows(threads, "comment", ["a.ts", "b.ts"]).map((t) => t.id)).toEqual(["4", "2"]);
  });

  it("counts each kind", () => {
    expect(kindCounts(threads)).toEqual({ all: 4, comment: 2, question: 1, note: 1 });
  });

  it("formats the compact row's parts", () => {
    expect(lineRange(12)).toBe("12");
    expect(lineRange(12, 12)).toBe("12");
    expect(lineRange(12, 18)).toBe("12–18");
    expect(threadAudience("comment")).toBe("GitHub");
    expect(threadAudience("note")).toBe("only you");
    expect(threadExcerpt("a\n\nb   c")).toBe("a b c");
    expect(threadExcerpt("x".repeat(120)).length).toBe(109);
    const replies = [
      { id: "a", author: "x", kind: "ai" as const, timestamp: "", body_markdown: "" },
      { id: "b", author: "y", kind: "you" as const, timestamp: "", body_markdown: "" },
    ];
    expect(replyTally({ replies })).toEqual({ replies: 2, ai: 1 });
  });

  it("hides GitHub comments the diff hides, and keeps every private thread", () => {
    const vis = { ...DEFAULT_COMMENT_VISIBILITY };
    const listed = panelThreads(
      [...threads, thread({ id: "5", kind: "question", resolved: true })],
      vis,
    ).map((t) => t.id);
    expect(listed).toEqual(["4", "1", "3", "5"]);
  });

  it("carries the old Notes sub-filter over once", () => {
    const s = new MemoryStorage();
    s.setItem("notesPanelSubTab", "questions");
    expect(loadKindFilter(s)).toBe("question");
    expect(s.getItem("notesPanelSubTab")).toBeNull();
    expect(s.getItem(COMMENTS_KIND_KEY)).toBe("question");
    s.setItem(COMMENTS_KIND_KEY, "note");
    expect(loadKindFilter(s)).toBe("note");
  });
});

describe("comments panel status filter", () => {
  const threads = [
    thread({ id: "open", kind: "note" }),
    thread({ id: "moved", kind: "comment", changed_since: true }),
    thread({ id: "closed", kind: "comment", resolved: true, changed_since: true }),
    thread({ id: "asked", kind: "question", resolved: true }),
  ];

  it("reads a thread's status in the Log's order: resolved over changed since over open", () => {
    expect(threads.map(threadStatus)).toEqual(["open", "changed_since", "resolved", "resolved"]);
  });

  it("offers the Log's words for the statuses a listed thread can have", () => {
    expect(STATUS_FILTERS.map((f) => f.label)).toEqual(["Any", "open", "changed since", "resolved"]);
  });

  it("counts each status and narrows the list to one", () => {
    expect(statusCounts(threads)).toEqual({ all: 4, open: 1, changed_since: 1, resolved: 2 });
    expect(byStatus(threads, "changed_since").map((t) => t.id)).toEqual(["moved"]);
    expect(byStatus(threads, "resolved").map((t) => t.id)).toEqual(["closed", "asked"]);
    expect(byStatus(threads, "all")).toHaveLength(4);
  });

  it("crosses with the kind filter so each chip counts the list the other leaves", () => {
    expect(statusCounts(byKind(threads, "comment"))).toEqual({ all: 2, open: 0, changed_since: 1, resolved: 1 });
    expect(kindCounts(byStatus(threads, "resolved"))).toEqual({ all: 2, comment: 1, question: 1, note: 0 });
  });

  it("copies the whole kind, annotations under All, while no status is picked", () => {
    const opts = quickCopyOpts("all", "all", threads);
    expect(opts).toMatchObject({ includeComments: true, includeQuestions: true, includeNotes: true, includeAnnotations: true });
    expect(opts.onlyUnresolved).toBe(false);
    expect(opts.includeCommentIds).toBeUndefined();
    expect(quickCopyOpts("note", "all", threads)).toMatchObject({ includeComments: false, includeNotes: true, includeAnnotations: false });
  });

  it("copies exactly the threads a status leaves on screen, by id", () => {
    const open = quickCopyOpts("all", "open", byStatus(threads, "open"));
    expect(open).toMatchObject({ includeCommentIds: [], includeQuestionIds: [], includeNoteIds: ["open"], includeAnnotations: false });
    const moved = quickCopyOpts("all", "changed_since", byStatus(threads, "changed_since"));
    expect(moved).toMatchObject({ includeCommentIds: ["moved"], includeQuestionIds: [], includeNoteIds: [] });
    const closed = quickCopyOpts("comment", "resolved", byKind(byStatus(threads, "resolved"), "comment"));
    expect(closed).toMatchObject({ includeComments: true, includeQuestions: false, includeCommentIds: ["closed"] });
    expect(closed.onlyUnresolved).toBe(false);
  });

  it("says plainly when a status leaves nothing", () => {
    expect(STATUS_EMPTY).toEqual({
      open: "No open threads.",
      changed_since: "No thread has changed since it was written.",
      resolved: "No resolved threads.",
    });
  });
});

describe("risksPanel", () => {
  const files = [
    { path: "db/1.sql", reviewed: false, risk_tier: "high" as const, risk_rule: { key: "db/**", label: "Migrations", source: "project" as const } },
    { path: "src/app.ts", reviewed: true, risk_tier: "ai" as const, risk_rule: { key: "*.ts", label: null, source: "user" as const } },
    { path: "src/util.ts", reviewed: false, risk: "low" as const, risk_tier: "ai" as const, risk_rule: null },
    { path: "README.md", reviewed: false, risk_tier: "ai" as const },
  ];
  const ai = [{ path: "src/app.ts", risk: "high" as const, risk_reason: "Auth path", summary: "" }];

  it("lets a declared tier win and the review rate only ai files", () => {
    const rows = riskRows(files, ai);
    expect(rows.map((r) => [r.path, r.shown])).toEqual([
      ["db/1.sql", "high"],
      ["src/app.ts", "high"],
      ["src/util.ts", "low"],
      ["README.md", "ai"],
    ]);
    expect(rows[0].aiReason).toBeNull();
    expect(rows[1].aiReason).toBe("Auth path");
    expect(rows[1].rule?.key).toBe("*.ts");
    expect(rows[3].rule).toBeNull();
  });

  it("does not let the review override a declared tier", () => {
    const rows = riskRows(
      [files[0]],
      [{ path: "db/1.sql", risk: "low", risk_reason: "small", summary: "" }],
    );
    expect(rows[0].shown).toBe("high");
    expect(rows[0].aiReason).toBeNull();
  });

  it("reads a file without a snapshot tier as ai", () => {
    expect(riskRows([{ path: "x.ts", reviewed: false }], [])[0].shown).toBe("ai");
  });

  it("groups by tier and counts the unreviewed high files", () => {
    const rows = riskRows(files, ai);
    expect(groupRiskRows(rows).map((g) => [g.tier, g.rows.length])).toEqual([
      ["high", 2],
      ["low", 1],
      ["ai", 1],
    ]);
    expect(tierCounts(rows)).toEqual({ high: 2, med: 0, low: 1, ai: 1 });
    expect(unreviewedHigh(rows)).toBe(1);
    expect(tierHeading("ai")).toBe("AI · not rated yet");
  });
});

function item(over: Partial<DetachedItem> & Pick<DetachedItem, "kind" | "id">): DetachedItem {
  return { file: "src/a.ts", original_line: 12, reason: "line_gone", near: null, title: "t", ...over };
}

describe("Could not reattach", () => {
  const you = { id: "r", author: "You", kind: "you" as const, timestamp: "", body_markdown: "mine" };
  const threads = [
    thread({ id: "q-1", kind: "question", detached: true, stale: true }),
    thread({ id: "n-1", kind: "note", detached: true, stale: true }),
    thread({ id: "c-mine", kind: "comment", detached: true, stale: true, github_id: 7, root: you }),
    thread({ id: "c-theirs", kind: "comment", detached: true, stale: true, github_id: 8 }),
    thread({ id: "c-local", kind: "comment", detached: true, stale: true, github_id: null, root: you }),
    thread({ id: "q-placed", kind: "question" }),
  ];
  const findings = [finding({ id: "f-gone", place: "detached", line: null, hunk_index: null, original_line: 12 })];
  const detached = [
    item({ kind: "finding", id: "f-gone", reason: "ambiguous", near: 14 }),
    item({ kind: "question", id: "q-1" }),
    item({ kind: "note", id: "n-1", reason: "file_left_diff" }),
    item({ kind: "comment", id: "c-mine" }),
    item({ kind: "comment", id: "c-theirs" }),
    item({ kind: "comment", id: "c-local" }),
  ];
  const ai = { detached, threads, findings };
  const actions = (id: string) =>
    detachedRows(ai, id.startsWith("f-") ? "findings" : "comments")
      .find((row) => row.id === id)
      ?.actions.map((a) => ("command" in a ? `${a.label}:${a.command}` : a.label));

  it("lists each tab's kinds, with the count for its label", () => {
    expect(detachedRows(ai, "findings").map((r) => r.id)).toEqual(["f-gone"]);
    expect(detachedRows(ai, "comments").map((r) => r.id)).toEqual(["q-1", "n-1", "c-mine", "c-theirs", "c-local"]);
    expect(detachedCount(ai, "findings")).toBe(1);
    expect(detachedCount(ai, "comments")).toBe(5);
    expect(detachedCount(null, "comments")).toBe(0);
  });

  it("shows each row's original line and reason", () => {
    const [row] = detachedRows(ai, "findings");
    expect(row.originalLine).toBe(12);
    expect(row.reason).toBe("line repeats, near line 14");
    expect(detachedReason({ reason: "file_left_diff", near: null })).toBe("file left the diff");
    expect(detachedReason({ reason: "line_gone", near: null })).toBe("line edited or deleted");
  });

  it("Could not reattach lists detached rows with Hide outdated on", () => {
    const vis = { ...DEFAULT_COMMENT_VISIBILITY, hideResolved: true, hideOutdated: true, hideAll: true };
    expect(panelThreads(threads, vis).map((t) => t.id)).toEqual(["q-placed"]);
    expect(detachedRows(ai, "comments")).toHaveLength(5);
  });

  it("detached rows are not double-listed in the Comments tab", () => {
    const listed = panelThreads(threads, { ...DEFAULT_COMMENT_VISIBILITY, hideOutdated: false }).map((t) => t.id);
    expect(listed).toEqual(["q-placed"]);
  });

  it("detached rows are not double-listed in the Findings tab", () => {
    const placed = finding({ id: "f-here" });
    const view = findingsPanelView([...findings, placed], [], { severity: "all", minTrust: "informational", showResolved: false });
    expect(view.rows.map((f) => f.id)).toEqual(["f-here"]);
    expect(view.openCount).toBe(1);
    expect(scopeToReviewer({ findings: [...findings, placed] }, "all").open.map((f) => f.id)).toEqual(["f-here"]);
  });

  it("detached finding offers Resolve and Dismiss, never Delete", () => {
    expect(actions("f-gone")).toEqual(["Resolve:resolve_finding", "Dismiss"]);
  });

  it("detached question offers Close and Delete mapped to resolve_thread and delete_thread", () => {
    expect(actions("q-1")).toEqual(["Close:resolve_thread", "Delete:delete_thread"]);
    expect(actions("n-1")).toEqual(["Close:resolve_thread", "Delete:delete_thread"]);
  });

  it("your posted comment is deleted on GitHub, a local one locally", () => {
    expect(actions("c-mine")).toEqual(["Close:resolve_thread", "Delete:delete_github_comment"]);
    expect(actions("c-local")).toEqual(["Close:resolve_thread", "Delete:delete_thread"]);
  });

  it("another author's detached comment offers Close only", () => {
    expect(actions("c-theirs")).toEqual(["Close:resolve_thread"]);
  });

  it("keeps a row whose thread is not in hand, offering Close only", () => {
    const rows = detachedRows({ ...ai, threads: [] }, "comments");
    expect(rows).toHaveLength(5);
    expect(rows.find((r) => r.id === "c-mine")?.actions.map((a) => a.label)).toEqual(["Close"]);
  });

  it("finding from an earlier review carries its tag", () => {
    expect(findingPlaceTags(finding({ earlier_review: true }))).toEqual(["from an earlier review"]);
  });
});

describe("Could not reattach: confirm, labels and counts", () => {
  const you = { id: "r", author: "You", kind: "you" as const, timestamp: "", body_markdown: "mine" };
  const threads = [
    thread({ id: "q-1", kind: "question", file: "a.ts", detached: true, stale: true, root: you }),
    thread({ id: "c-ann", kind: "comment", file: "a.ts", detached: true, stale: true, github_id: 3 }),
  ];
  const findings = [
    finding({ id: "f-1", place: "detached", line: null, title: "Leak" }),
    finding({ id: "f-2", place: "detached", line: null, title: "Race" }),
  ];
  const detached = [
    item({ kind: "finding", id: "f-1", file: "a.ts" }),
    item({ kind: "finding", id: "f-2", file: "a.ts" }),
    item({ kind: "question", id: "q-1", file: "a.ts" }),
    item({ kind: "comment", id: "c-ann", file: "a.ts" }),
  ];
  const ai = { detached, threads, findings };

  it("a delete in the section asks for a second click before it is sent", () => {
    const [row] = detachedRows(ai, "comments");
    const key = deleteKey(row);
    expect(deleteLabel(null, key)).toBe("Delete");
    const first = pressDelete(null, key);
    expect(first).toEqual({ armed: key, send: false });
    expect(deleteLabel(first.armed, key)).toBe("Confirm delete");
    expect(pressDelete(first.armed, key)).toEqual({ armed: null, send: true });
    expect(pressDelete(first.armed, "note:n-9")).toEqual({ armed: "note:n-9", send: false });
  });

  it("each action's accessible label names its row", () => {
    const [question, comment] = detachedRows(ai, "comments");
    expect(actionLabel(question, "Close")).toBe("Close question on a.ts:12");
    expect(actionLabel(comment, "Close")).toBe("Close comment by ann on a.ts:12");
    const [leak] = detachedRows(ai, "findings");
    expect(actionLabel(leak, "Dismiss")).toBe('Dismiss finding "Leak" on a.ts:12');
  });

  it("the tab's accessible name carries the count that could not reattach", () => {
    expect(detachedTabLabel(2)).toBe("2 could not reattach");
    expect(detachedTabLabel(0)).toBe("");
  });

  it("with every finding detached the Findings tab says so instead of No findings", () => {
    expect(emptyFindingsStatus(2)).toEqual({ text: "No placed findings; 2 could not reattach", tone: "text-warning" });
    expect(emptyFindingsStatus(0).text).toBe("No findings.");
  });

  it("the collapsed rail and the tabs share one count, detached included", () => {
    const counts = panelTabCounts(ai, "all", DEFAULT_COMMENT_VISIBILITY);
    expect(counts).toEqual({ findings: 0, findingsDetached: 2, comments: 0, commentsDetached: 2 });
  });
});

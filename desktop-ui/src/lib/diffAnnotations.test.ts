import { describe, expect, it } from "bun:test";
import {
  annotationVersion,
  buildAnnotationIndex,
  fallbackFindings,
  fallbackThreadsForHunk,
  findingBelongsToHunk,
  findingMarkLabel,
  findingPlaceTags,
  findingRendersInline,
  findingReviewSide,
  findingsForDiff,
  findingsForLine,
  findingsForSplitRow,
  type FindingView,
  hunkLevelFindings,
  lineHasAnchorRangeHighlight,
  threadAnchorEnd,
  threadsForLine,
  type AnnotationIndex,
  type CommentVisibility,
  type HunkQuery,
} from "./diffAnnotations";
import type { FileView, FlatFinding, HunkView, Line, ThreadView } from "./pageTypes";

const VIS_OFF: CommentVisibility = {
  hideAll: false,
  hideResolved: false,
  hideOutdated: false,
  hideComments: false,
  hideFindings: false,
  hideQuestions: false,
  hideNotes: false,
};

function mkLine(opts: Partial<Line> & Pick<Line, "kind">): Line {
  return {
    old_num: null,
    new_num: null,
    text: "",
    ...opts,
  };
}

function mkThread(opts: Partial<ThreadView> & Pick<ThreadView, "id" | "file" | "line">): ThreadView {
  return {
    kind: "comment",
    source: "local",
    stale: false,
    detached: false,
    unverified: false,
    changed_since: false,
    resolved: false,
    root: { id: opts.id + ":root", author: "me", kind: "you", timestamp: "", body_markdown: "" },
    replies: [],
    promoted_to: null,
    ...opts,
  };
}

function mkFinding(opts: Partial<FlatFinding> & Pick<FlatFinding, "id" | "file">): FlatFinding {
  return {
    line: null,
    hunk_index: null,
    place: "original",
    original_line: null,
    earlier_review: false,
    severity: "med",
    confidence: "tentative",
    lens_category: "",
    resolved: false,
    expert_label: null,
    agent_label: "General",
    raised_by: [],
    providers: [],
    security_stage: false,
    pre_existing: false,
    mark: null,
    title: "t",
    message_markdown: "",
    promoted_to: null,
    thread_id: null,
    ...opts,
  };
}

function mkHunk(opts: Partial<HunkView> & Pick<HunkView, "new_start" | "new_count" | "lines">): HunkView {
  return {
    header: "@@",
    old_start: opts.new_start,
    old_count: opts.new_count,
    threads: [],
    ...opts,
  };
}

function mkFile(path: string, hunks: HunkView[]): FileView {
  return {
    path,
    status: "modified",
    additions: 0,
    deletions: 0,
    reviewed: false,
    compacted: false,
    risk: null,
    finding_count: 0,
    comment_count: 0,
    question_count: 0,
    hunks,
    source_index: 0,
    cache_key: path,
  };
}

const FILE = "src/foo.ts";

const hunkLines: Line[] = [
  mkLine({ kind: "context", old_num: 9, new_num: 10, text: "ctx" }),
  mkLine({ kind: "del", old_num: 10, new_num: null, text: "old" }),
  mkLine({ kind: "add", old_num: null, new_num: 11, text: "new" }),
  mkLine({ kind: "context", old_num: 11, new_num: 12, text: "ctx2" }),
  mkLine({ kind: "add", old_num: null, new_num: 13, text: "added" }),
];
const hunk = mkHunk({ new_start: 10, new_count: 4, lines: hunkLines });

function hunkQuery(
  idx: AnnotationIndex,
  vis: CommentVisibility = VIS_OFF,
  lines: Line[] = hunkLines,
): HunkQuery {
  return { idx, filePath: FILE, hunkIndex: 0, hunkLines: lines, mode: "branch", vis };
}

const baseThread = mkThread({ id: "t1", file: FILE, line: 13 });
const resolvedThread = mkThread({ id: "t2", file: FILE, line: 13, resolved: true });
const staleThread = mkThread({ id: "t3", file: FILE, line: 13, stale: true });
const fallbackThread = mkThread({ id: "t4", file: FILE, line: 999 });
const ownedThread = mkThread({ id: "tOwned", file: FILE, line: 13 });

function buildFixture(): { ai: { threads: ThreadView[]; findings: FlatFinding[] }; files: FileView[] } {
  const findings: FlatFinding[] = [
    mkFinding({ id: "f-line-12", file: FILE, line: 12, hunk_index: 0 }),
    mkFinding({ id: "f-line-13", file: FILE, line: 13, hunk_index: 0 }),
    mkFinding({ id: "f-del-only", file: FILE, line: 10, hunk_index: 0 }),
    mkFinding({ id: "f-hunk", file: FILE, line: null, hunk_index: 0 }),
    mkFinding({ id: "f-owned", file: FILE, line: 13, hunk_index: 0, thread_id: "tOwned" }),
    mkFinding({ id: "f-outside", file: FILE, line: 999, hunk_index: 0 }),
  ];
  const h = { ...hunk, threads: [baseThread, resolvedThread, staleThread, fallbackThread, ownedThread] };
  return {
    ai: { threads: [baseThread, resolvedThread, staleThread, ownedThread], findings },
    files: [mkFile(FILE, [h])],
  };
}

describe("findingMarkLabel", () => {
  it("shows the wire mark and computes none", () => {
    const f = (opts: Partial<FlatFinding>) => mkFinding({ id: "f", file: "a.ts", ...opts });
    expect(findingMarkLabel(f({ severity: "high", mark: "nit" }))).toBe("Nit");
    expect(findingMarkLabel(f({ severity: "low", mark: "important" }))).toBe("Important");
    expect(findingMarkLabel(f({ mark: "pre-existing" }))).toBe("Pre-existing");
    expect(findingMarkLabel(f({ severity: "high", pre_existing: true, mark: null }))).toBeNull();
  });
});

describe("findingsForDiff", () => {
  const active = mkFinding({ id: "active", file: FILE, line: 1 });
  const done = mkFinding({ id: "done", file: FILE, line: 2, resolved: true });
  const payload = { threads: [], findings: [active], resolved_findings: [done] };
  const open: FindingView = { showResolved: false, minTrust: "informational" };

  it("draws only the active list until asked", () => {
    expect(findingsForDiff(payload, open).map((f) => f.id)).toEqual(["active"]);
  });

  it("merges the resolved rows in when the toggle is on", () => {
    expect(findingsForDiff(payload, { ...open, showResolved: true }).map((f) => f.id)).toEqual([
      "active",
      "done",
    ]);
  });

  it("tolerates a payload with no resolved array", () => {
    expect(
      findingsForDiff({ threads: [], findings: [active] }, { ...open, showResolved: true }).map(
        (f) => f.id,
      ),
    ).toEqual(["active"]);
  });

  it("hides findings below the gate, and counts what it hid", () => {
    const tentative = mkFinding({ id: "tent", file: FILE, line: 3, confidence: "tentative" });
    const informational = mkFinding({
      id: "info",
      file: FILE,
      line: 4,
      confidence: "informational",
    });
    const graded = { threads: [], findings: [tentative, informational] };
    const gated: FindingView = { showResolved: false, minTrust: "tentative" };

    expect(findingsForDiff(graded, gated).map((f) => f.id)).toEqual(["tent"]);

    expect(findingsForDiff(graded, open).map((f) => f.id)).toEqual(["tent", "info"]);
  });

  it("shows escalations in the diff even when their confidence is below the gate", () => {
    const escalated = mkFinding({ id: "escalated", file: FILE, line: null, hunk_index: 0, confidence: "informational", arbiter_verdict: "escalated" });
    const ordinary = mkFinding({ id: "ordinary", file: FILE, line: 4, confidence: "informational" });
    const visible = findingsForDiff({ threads: [], findings: [escalated, ordinary] }, { showResolved: false, minTrust: "confirmed" });
    expect(visible.map((f) => f.id)).toEqual(["escalated"]);
  });
});

describe("buildAnnotationIndex", () => {
  it("populates all index maps", () => {
    const { ai, files } = buildFixture();
    const idx = buildAnnotationIndex(ai, files, "branch", VIS_OFF);

    expect(idx.findingsByFileLine.get(`${FILE}:13`)?.length).toBe(2);
    expect(idx.findingsByFileLine.get(`${FILE}:12`)?.length).toBe(1);
    expect(idx.findingsByFile.get(FILE)?.length).toBe(1);

    expect(idx.threadMap.get("t1")?.line).toBe(13);
    expect(idx.threadMap.get("tOwned")?.id).toBe("tOwned");

    expect(idx.findingThreadIds.has("tOwned")).toBe(true);
    expect(idx.findingThreadIds.has("t1")).toBe(false);

    expect(idx.threadsByHunk.get(`${FILE}#0`)?.length).toBe(5);
  });

  it("filters findings by agent while keeping finding-owned threads suppressed", () => {
    const testingThread = mkThread({ id: "tTesting", file: FILE, line: 12 });
    const generalOwnedThread = mkThread({ id: "tGeneralOwned", file: FILE, line: 13 });
    const h = { ...hunk, threads: [testingThread, generalOwnedThread] };
    const files = [mkFile(FILE, [h])];
    const ai = {
      threads: [testingThread, generalOwnedThread],
      findings: [
        mkFinding({
          id: "f-testing",
          file: FILE,
          line: 12,
          hunk_index: 0,
          agent_label: "Testing",
          thread_id: "tTesting",
        }),
        mkFinding({
          id: "f-general",
          file: FILE,
          line: 13,
          hunk_index: 0,
          agent_label: "General",
          thread_id: "tGeneralOwned",
        }),
      ],
    };

    const idx = buildAnnotationIndex(ai, files, "branch", VIS_OFF, { agentFilter: "Testing" });

    expect(idx.findingsByFileLine.get(`${FILE}:12`)?.map((f) => f.id)).toEqual(["f-testing"]);
    expect(idx.findingsByFileLine.get(`${FILE}:13`)).toBeUndefined();
    expect(idx.findingMap.has("f-testing")).toBe(true);
    expect(idx.findingMap.has("f-general")).toBe(false);
    expect(idx.findingThreadIds.has("tTesting")).toBe(true);
    expect(idx.findingThreadIds.has("tGeneralOwned")).toBe(true);
    expect(threadsForLine(hunkQuery(idx), 13)).toEqual([]);
  });

  it("filters findings by severity while keeping hidden finding-owned threads suppressed", () => {
    const highThread = mkThread({ id: "tHigh", file: FILE, line: 12 });
    const lowOwnedThread = mkThread({ id: "tLowOwned", file: FILE, line: 13 });
    const h = { ...hunk, threads: [highThread, lowOwnedThread] };
    const files = [mkFile(FILE, [h])];
    const ai = {
      threads: [highThread, lowOwnedThread],
      findings: [
        mkFinding({
          id: "f-high",
          file: FILE,
          line: 12,
          hunk_index: 0,
          severity: "high",
          thread_id: "tHigh",
        }),
        mkFinding({
          id: "f-low",
          file: FILE,
          line: 13,
          hunk_index: 0,
          severity: "low",
          thread_id: "tLowOwned",
        }),
      ],
    };

    const idx = buildAnnotationIndex(ai, files, "branch", VIS_OFF, { agentFilter: "all", severityFilter: "high" });

    expect(idx.findingsByFileLine.get(`${FILE}:12`)?.map((f) => f.id)).toEqual(["f-high"]);
    expect(idx.findingsByFileLine.get(`${FILE}:13`)).toBeUndefined();
    expect(idx.findingThreadIds.has("tHigh")).toBe(true);
    expect(idx.findingThreadIds.has("tLowOwned")).toBe(true);
    expect(threadsForLine(hunkQuery(idx), 13)).toEqual([]);
  });
});

describe("findingsForLine", () => {
  it("returns line-anchored findings", () => {
    const { ai, files } = buildFixture();
    const idx = buildAnnotationIndex(ai, files, "branch", VIS_OFF);
    const out = findingsForLine(hunkQuery(idx), 13, false);
    expect(out.map((f) => f.id).sort()).toEqual(["f-line-13", "f-owned"]);
  });

  it("skipDelDuplicate drops del-row findings when a matching new_num exists", () => {
    const { ai, files } = buildFixture();
    const idx = buildAnnotationIndex(ai, files, "branch", VIS_OFF);
    const out = findingsForLine(hunkQuery(idx), 13, true);
    expect(out.length).toBe(0);
  });
});

describe("findingRendersInline", () => {
  it("true when finding's line appears in hunkLines (and not suppressed)", () => {
    const { ai } = buildFixture();
    const f = ai.findings.find((x) => x.id === "f-line-13")!;
    expect(findingRendersInline(f, FILE, 0, hunkLines, "branch")).toBe(true);
  });

  it("false in branch mode when hunk_index mismatches", () => {
    const { ai } = buildFixture();
    const f = ai.findings.find((x) => x.id === "f-line-13")!;
    expect(findingRendersInline(f, FILE, 99, hunkLines, "branch")).toBe(false);
  });

  it("del-only finding (line not in new_num set) still renders inline at the del row", () => {
    const { ai } = buildFixture();
    const f = ai.findings.find((x) => x.id === "f-del-only")!;
    expect(findingRendersInline(f, FILE, 0, hunkLines, "branch")).toBe(true);
  });
});

describe("findingBelongsToHunk", () => {
  it("branch mode: requires matching hunk_index", () => {
    const f = mkFinding({ id: "x", file: FILE, hunk_index: 0 });
    expect(findingBelongsToHunk(f, FILE, 0, hunk, "branch")).toBe(true);
    expect(findingBelongsToHunk(f, FILE, 1, hunk, "branch")).toBe(false);
  });

  it("non-branch mode: uses line range when hunk_index null", () => {
    const f = mkFinding({ id: "y", file: FILE, hunk_index: null, line: 12 });
    expect(findingBelongsToHunk(f, FILE, 0, hunk, "unstaged")).toBe(true);
    const fOut = mkFinding({ id: "z", file: FILE, hunk_index: null, line: 99 });
    expect(findingBelongsToHunk(fOut, FILE, 0, hunk, "unstaged")).toBe(false);
  });
});

describe("hunkLevelFindings", () => {
  it("returns no-line findings owned by hunk", () => {
    const { ai, files } = buildFixture();
    const idx = buildAnnotationIndex(ai, files, "branch", VIS_OFF);
    const out = hunkLevelFindings(idx, FILE, 0, hunk, "branch");
    expect(out.map((f) => f.id)).toEqual(["f-hunk"]);
  });
});

describe("fallbackFindings", () => {
  it("returns line-anchored findings whose line is NOT rendered (e.g. outside hunk range)", () => {
    const sparseLines: Line[] = [
      mkLine({ kind: "context", old_num: 9, new_num: 10, text: "" }),
      mkLine({ kind: "context", old_num: 12, new_num: 13, text: "" }),
    ];
    const sparseHunk = mkHunk({ new_start: 10, new_count: 4, lines: sparseLines });
    const findings: FlatFinding[] = [
      mkFinding({ id: "fb", file: FILE, line: 12, hunk_index: 0 }),
    ];
    const files: FileView[] = [mkFile(FILE, [sparseHunk])];
    const idx = buildAnnotationIndex({ threads: [], findings }, files, "branch", VIS_OFF);
    const out = fallbackFindings(hunkQuery(idx, VIS_OFF, sparseLines), sparseHunk);
    expect(out.map((f) => f.id)).toEqual(["fb"]);
  });
});

describe("findingsForSplitRow", () => {
  it("dedupes a finding that matches both left and right line numbers", () => {
    const { ai, files } = buildFixture();
    const idx = buildAnnotationIndex(ai, files, "branch", VIS_OFF);
    const out = findingsForSplitRow(hunkQuery(idx), 13, 13);
    const ids = out.map((f) => f.id);
    expect(ids).toEqual(["f-line-13", "f-owned"]);
  });
});

describe("threadsForLine", () => {
  it("filters out finding-owned threads and applies hideResolved/hideOutdated/hideAll", () => {
    const { ai, files } = buildFixture();
    const idx = buildAnnotationIndex(ai, files, "branch", VIS_OFF);

    const all = threadsForLine(hunkQuery(idx), 13);
    expect(all.map((t) => t.id).sort()).toEqual(["t1", "t2", "t3"]);

    const hideResolved = threadsForLine(hunkQuery(idx, { ...VIS_OFF, hideResolved: true }), 13);
    expect(hideResolved.map((t) => t.id).sort()).toEqual(["t1", "t3"]);

    const hideOutdated = threadsForLine(hunkQuery(idx, { ...VIS_OFF, hideOutdated: true }), 13);
    expect(hideOutdated.map((t) => t.id).sort()).toEqual(["t1", "t2"]);

    const hideAll = threadsForLine(hunkQuery(idx, { ...VIS_OFF, hideAll: true }), 13);
    expect(hideAll.length).toBe(0);
  });

  it("hides note threads under hideNotes and leaves other kinds", () => {
    const note = mkThread({ id: "tNote", file: FILE, line: 13, kind: "note" });
    const files = [mkFile(FILE, [mkHunk({ new_start: 10, new_count: 4, lines: hunkLines, threads: [baseThread, note] })])];
    const idx = buildAnnotationIndex({ threads: [], findings: [] }, files, "branch", VIS_OFF);
    expect(threadsForLine(hunkQuery(idx), 13).map((t) => t.id).sort()).toEqual(["t1", "tNote"]);
    const hidden = threadsForLine(hunkQuery(idx, { ...VIS_OFF, hideNotes: true }), 13);
    expect(hidden.map((t) => t.id)).toEqual(["t1"]);
  });

  it("places multi-line threads at line_end, not line_start", () => {
    const rangeThread = mkThread({ id: "t-range", file: FILE, line: 11, line_end: 13 });
    const hunkWithRange: HunkView = {
      ...hunk,
      threads: [rangeThread],
    };
    const file: FileView = {
      path: FILE,
      status: "modified",
      additions: 1,
      deletions: 0,
      reviewed: false,
      compacted: false,
      risk: null,
      finding_count: 0,
      comment_count: 1,
      question_count: 0,
      hunks: [hunkWithRange],
      source_index: 0,
      cache_key: `${FILE}#0`,
    };
    const ai = { threads: [rangeThread], findings: [] as FlatFinding[] };
    const idx = buildAnnotationIndex(ai, [file], "branch", VIS_OFF);
    expect(threadsForLine(hunkQuery(idx), 11).map((t) => t.id)).toEqual([]);
    expect(threadsForLine(hunkQuery(idx), 13).map((t) => t.id)).toEqual(["t-range"]);
    expect(threadAnchorEnd(rangeThread)).toBe(13);
    expect(lineHasAnchorRangeHighlight(idx, FILE, 12, "new", VIS_OFF)).toBe(true);
    expect(lineHasAnchorRangeHighlight(idx, FILE, 10, "new", VIS_OFF)).toBe(false);
  });

  it("side=old returns only LEFT threads; side=new returns only RIGHT", () => {
    const left = mkThread({ id: "t-left", file: FILE, line: 13, side: "LEFT" });
    const right = mkThread({ id: "t-right", file: FILE, line: 13, side: "RIGHT" });
    const hunkWithSides: HunkView = { ...hunk, threads: [left, right] };
    const file: FileView = {
      path: FILE,
      status: "modified",
      additions: 1,
      deletions: 1,
      reviewed: false,
      compacted: false,
      risk: null,
      finding_count: 0,
      comment_count: 2,
      question_count: 0,
      hunks: [hunkWithSides],
      source_index: 0,
      cache_key: `${FILE}#0`,
    };
    const ai = { threads: [left, right], findings: [] as FlatFinding[] };
    const idx = buildAnnotationIndex(ai, [file], "branch", VIS_OFF);
    expect(threadsForLine(hunkQuery(idx), 13, "old").map((t) => t.id)).toEqual(["t-left"]);
    expect(threadsForLine(hunkQuery(idx), 13, "new").map((t) => t.id)).toEqual(["t-right"]);
  });
});

describe("findingReviewSide", () => {
  it("uses new when the line has a new_num", () => {
    const f = mkFinding({ id: "f-add", file: FILE, line: 13 });
    expect(findingReviewSide(f, hunkLines)).toBe("new");
  });

  it("uses old for a del-only line", () => {
    const f = mkFinding({ id: "f-del", file: FILE, line: 42 });
    const lines: Line[] = [
      mkLine({ kind: "del", old_num: 42, text: "gone" }),
      mkLine({ kind: "add", old_num: null, new_num: 43, text: "here" }),
    ];
    expect(findingReviewSide(f, lines)).toBe("old");
  });

  it("defaults to new when unanchored", () => {
    const f = mkFinding({ id: "f-file", file: FILE, line: null });
    expect(findingReviewSide(f, [])).toBe("new");
  });

  it("prefers new when the same number exists as del and add", () => {
    const f = mkFinding({ id: "f-both", file: FILE, line: 10 });
    const lines: Line[] = [
      mkLine({ kind: "del", old_num: 10, text: "gone" }),
      mkLine({ kind: "add", old_num: null, new_num: 10, text: "here" }),
    ];
    expect(findingReviewSide(f, lines)).toBe("new");
  });
});

describe("fallbackThreadsForHunk", () => {
  it("returns visible threads not anchored to any rendered line", () => {
    const { ai, files } = buildFixture();
    const idx = buildAnnotationIndex(ai, files, "branch", VIS_OFF);
    const rendered = new Set<number>([13]);
    const out = fallbackThreadsForHunk(hunkQuery(idx), rendered);
    expect(out.map((t) => t.id)).toEqual(["t4"]);
  });
});

describe("annotationVersion", () => {
  function fix() {
    return buildFixture();
  }

  it("is stable for identical inputs", () => {
    const a = fix();
    const v1 = annotationVersion(a.ai, a.files, "branch", VIS_OFF);
    const v2 = annotationVersion(a.ai, a.files, "branch", VIS_OFF);
    expect(v1).toBe(v2);
  });

  it("changes when ai.threads gains a thread", () => {
    const a = fix();
    const v1 = annotationVersion(a.ai, a.files, "branch", VIS_OFF);
    const ai2 = { ...a.ai, threads: [...a.ai.threads, mkThread({ id: "new", file: FILE, line: 10 })] };
    const v2 = annotationVersion(ai2, a.files, "branch", VIS_OFF);
    expect(v1).not.toBe(v2);
  });

  it("changes when a thread's resolved flips", () => {
    const a = fix();
    const v1 = annotationVersion(a.ai, a.files, "branch", VIS_OFF);
    const flipped = a.ai.threads.map((t) => t.id === "t1" ? { ...t, resolved: true } : t);
    const v2 = annotationVersion({ ...a.ai, threads: flipped }, a.files, "branch", VIS_OFF);
    expect(v1).not.toBe(v2);
  });

  it("changes when only hunk.threads gains a thread (no ai.threads delta)", () => {
    const a = fix();
    const v1 = annotationVersion(a.ai, a.files, "branch", VIS_OFF);
    const file = a.files[0];
    const h0 = file.hunks[0];
    const updated: FileView = { ...file, hunks: [{ ...h0, threads: [...h0.threads, mkThread({ id: "perHunkOnly", file: FILE, line: 11 })] }] };
    const v2 = annotationVersion(a.ai, [updated], "branch", VIS_OFF);
    expect(v1).not.toBe(v2);
  });

  it("changes when findings change", () => {
    const a = fix();
    const v1 = annotationVersion(a.ai, a.files, "branch", VIS_OFF);
    const v2 = annotationVersion({ ...a.ai, findings: [...a.ai.findings, mkFinding({ id: "newFinding", file: FILE })] }, a.files, "branch", VIS_OFF);
    expect(v1).not.toBe(v2);
  });

  it("changes when a finding receives an escalation verdict", () => {
    const a = fix();
    const v1 = annotationVersion(a.ai, a.files, "branch", VIS_OFF);
    const updated = a.ai.findings.map((f, i) => i === 0 ? { ...f, arbiter_verdict: "escalated" as const } : f);
    expect(annotationVersion({ ...a.ai, findings: updated }, a.files, "branch", VIS_OFF)).not.toBe(v1);
  });

  it("changes when visibility bits flip", () => {
    const a = fix();
    const v1 = annotationVersion(a.ai, a.files, "branch", VIS_OFF);
    const v2 = annotationVersion(a.ai, a.files, "branch", { ...VIS_OFF, hideResolved: true });
    expect(v1).not.toBe(v2);
  });

  it("changes when mode changes", () => {
    const a = fix();
    const v1 = annotationVersion(a.ai, a.files, "branch", VIS_OFF);
    const v2 = annotationVersion(a.ai, a.files, "unstaged", VIS_OFF);
    expect(v1).not.toBe(v2);
  });

  it("changes when agent filter changes", () => {
    const a = fix();
    const v1 = annotationVersion(a.ai, a.files, "branch", VIS_OFF, { agentFilter: "General" });
    const v2 = annotationVersion(a.ai, a.files, "branch", VIS_OFF, { agentFilter: "Testing" });
    expect(v1).not.toBe(v2);
  });

  it("changes when severity filter changes", () => {
    const a = fix();
    const v1 = annotationVersion(a.ai, a.files, "branch", VIS_OFF, { agentFilter: "all", severityFilter: "all" });
    const v2 = annotationVersion(a.ai, a.files, "branch", VIS_OFF, { agentFilter: "all", severityFilter: "high" });
    expect(v1).not.toBe(v2);
  });
});

describe("reattached findings", () => {
  it("detached finding is not drawn inline", () => {
    const detached = mkFinding({ id: "gone", file: FILE, line: null, hunk_index: null, place: "detached", original_line: 13 });
    const placed = mkFinding({ id: "moved", file: FILE, line: 13, hunk_index: 0, place: "moved", original_line: 8 });
    const idx = buildAnnotationIndex({ threads: [], findings: [detached, placed] }, [mkFile(FILE, [hunk])], "branch", VIS_OFF);
    expect(idx.findingMap.has("gone")).toBe(false);
    expect(idx.findingsByFile.get(FILE)).toBeUndefined();
    expect(findingsForLine(hunkQuery(idx), 13, false).map((f) => f.id)).toEqual(["moved"]);
  });

  it("unverified finding is drawn with its tag", () => {
    const unverified = mkFinding({ id: "maybe", file: FILE, line: 12, hunk_index: 0, place: "unverified", original_line: 12 });
    const idx = buildAnnotationIndex({ threads: [], findings: [unverified] }, [mkFile(FILE, [hunk])], "branch", VIS_OFF);
    expect(findingsForLine(hunkQuery(idx), 12, false).map((f) => f.id)).toEqual(["maybe"]);
    expect(findingPlaceTags(unverified)).toEqual(["may have moved"]);
    expect(findingPlaceTags({ place: "outside_hunks", earlier_review: false })).toEqual(["outside diff"]);
    expect(findingPlaceTags({ place: "moved", earlier_review: false })).toEqual([]);
  });

  it("finding from an earlier review carries its tag", () => {
    const earlier = mkFinding({ id: "prof", file: FILE, line: 12, hunk_index: 0, earlier_review: true });
    const idx = buildAnnotationIndex({ threads: [], findings: [earlier] }, [mkFile(FILE, [hunk])], "branch", VIS_OFF);
    expect(findingsForLine(hunkQuery(idx), 12, false).map((f) => f.id)).toEqual(["prof"]);
    expect(findingPlaceTags(earlier)).toEqual(["from an earlier review"]);
  });

  it("moves the annotation version when a finding's place changes at the same line", () => {
    const original = mkFinding({ id: "f", file: FILE, line: 12, hunk_index: 0 });
    const unverified = { ...original, place: "unverified" as const };
    const files = [mkFile(FILE, [hunk])];
    expect(annotationVersion({ threads: [], findings: [original] }, files, "branch", VIS_OFF)).not.toBe(
      annotationVersion({ threads: [], findings: [unverified] }, files, "branch", VIS_OFF),
    );
  });
});

import { describe, expect, it } from "vitest";
import {
  COMPACTED_STUB_HEIGHT,
  DOCUMENT_PREVIEW_HEIGHT,
  IMAGE_PREVIEW_HEIGHT,
  FILE_HEADER_HEIGHT,
  HUNK_HEADER_HEIGHT,
  LINE_HEIGHT,
  NO_CHANGES_HEIGHT,
  PILLAR_HEADER_BASE_HEIGHT,
  estimatePillarHeaderHeight,
  estimateLazyStubHeight,
  estimateThreadHeight,
  estimateFindingHeight,
  diffLineCount,
  fileAnnotationFingerprint,
  filesRenderFingerprint,
  getFileBlock,
  applyCollapsedFiles,
  getCrossFileModel,
  rowLineOnSide,
  type CrossFileFlatRow,
  type RenderModelInputs,
} from "./diffRenderModel";
import { splitRows } from "./splitRows";
import type { PillarHeaderSpec } from "./tourModel";
import { rowIndexAtOffset, windowFromScrollVariable } from "./virtualWindow";
import {
  buildAnnotationIndex,
  findingsForDiff,
  type CommentVisibility,
} from "./diffAnnotations";
import type {
  Ai,
  FileView,
  FlatFinding,
  HunkView,
  Line,
  ThreadView,
} from "./pageTypes";

function line(opts: Partial<Line> & { kind: Line["kind"] }): Line {
  return {
    old_num: opts.old_num ?? null,
    new_num: opts.new_num ?? null,
    kind: opts.kind,
    text: opts.text ?? "",
    spans: opts.spans,
  };
}

function hunk(opts: {
  header?: string;
  old_start?: number;
  old_count?: number;
  new_start?: number;
  new_count?: number;
  lines: Line[];
  threads?: ThreadView[];
}): HunkView {
  return {
    header: opts.header ?? "@@ -1,1 +1,1 @@",
    old_start: opts.old_start ?? 1,
    old_count: opts.old_count ?? 1,
    new_start: opts.new_start ?? 1,
    new_count: opts.new_count ?? 1,
    lines: opts.lines,
    threads: opts.threads ?? [],
  };
}

function file(opts: Partial<FileView> & { path: string; hunks: HunkView[] }): FileView {
  return {
    path: opts.path,
    status: opts.status ?? "modified",
    additions: opts.additions ?? 0,
    deletions: opts.deletions ?? 0,
    reviewed: opts.reviewed ?? false,
    compacted: opts.compacted ?? false,
    risk: opts.risk ?? null,
    finding_count: opts.finding_count ?? 0,
    comment_count: opts.comment_count ?? 0,
    question_count: opts.question_count ?? 0,
    hunks: opts.hunks,
    is_lazy_stub: opts.is_lazy_stub,
    source_index: opts.source_index ?? 0,
    cache_key: opts.cache_key ?? `${opts.path}#0`,
    preview_key: opts.preview_key,
    old_path: opts.old_path,
    similarity: opts.similarity,
    kind: opts.kind,
  };
}

function thread(id: string, fileP: string, ln: number, extra: Partial<ThreadView> = {}): ThreadView {
  return {
    id,
    kind: "comment",
    file: fileP,
    line: ln,
    source: "local",
    stale: false,
    resolved: false,
    root: { id: `${id}-root`, author: "me", kind: "you", timestamp: "", body_markdown: "" },
    replies: [],
    promoted_to: null,
    ...extra,
  };
}

function finding(id: string, fileP: string, ln: number | null, extra: Partial<FlatFinding> = {}): FlatFinding {
  return {
    id,
    file: fileP,
    line: ln,
    hunk_index: null,
    severity: "low",
    expert_label: null,
    agent_label: "General",
    raised_by: [],
    providers: [],
    security_stage: false,
    pre_existing: false,
    mark: null,
    title: "",
    message_markdown: "",
    promoted_to: null,
    thread_id: null,
    ...extra,
  };
}

function emptyAi(threads: ThreadView[] = [], findings: FlatFinding[] = []): Ai {
  return {
    fresh: true,
    stale_reason: null,
    summary_markdown: null,
    agent_summaries: {},
    high: 0,
    med: 0,
    low: 0,
    local_comment_count: 0,
    github_comment_count: 0,
    comments: 0,
    questions: 0,
    threads,
    findings,
    file_risks: [],
    has_review_json: false,
    eligible_comment_count: 0,
    accepted_to_validate: 0,
    triage: null,
  };
}

const VIS_DEFAULT: CommentVisibility = {
  hideAll: false,
  hideResolved: false,
  hideOutdated: false,
  hideComments: false,
  hideFindings: false,
  hideQuestions: false,
  hideNotes: false,
};

interface MkInputsOptions {
  viewMode?: "unified" | "split";
  vis?: CommentVisibility;
  mode?: string;
}

function mkInputs(
  f: FileView,
  files: FileView[],
  ai: Ai,
  {
    viewMode = "unified",
    vis = VIS_DEFAULT,
    mode = "branch",
  }: MkInputsOptions = {},
): RenderModelInputs {
  return {
    file: f,
    viewMode,
    mode,
    annotationIndex: buildAnnotationIndex(ai, files, mode, vis),
    commentVisibility: vis,
  };
}

describe("getFileBlock — unified mode row enumeration", () => {
  it("emits file-header → hunk-header → content rows × N for each hunk", () => {
    const h1 = hunk({
      header: "@@ -1,3 +1,3 @@",
      lines: [
        line({ kind: "context", old_num: 1, new_num: 1, text: "a" }),
        line({ kind: "context", old_num: 2, new_num: 2, text: "b" }),
        line({ kind: "context", old_num: 3, new_num: 3, text: "c" }),
      ],
    });
    const h2 = hunk({
      header: "@@ -10,2 +10,2 @@",
      old_start: 10,
      old_count: 2,
      new_start: 10,
      new_count: 2,
      lines: [
        line({ kind: "context", old_num: 10, new_num: 10, text: "x" }),
        line({ kind: "context", old_num: 11, new_num: 11, text: "y" }),
      ],
    });
    const f = file({ path: "a.ts", hunks: [h1, h2] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi()));

    expect(block.rows.length).toBe(8);
    expect(block.rows[0].type).toBe("file-header");
    expect(block.rows[1].type).toBe("hunk-header");
    expect(block.rows[2].type).toBe("content-unified");
    expect(block.rows[3].type).toBe("content-unified");
    expect(block.rows[4].type).toBe("content-unified");
    expect(block.rows[5].type).toBe("hunk-header");
    expect(block.rows[6].type).toBe("content-unified");
    expect(block.rows[7].type).toBe("content-unified");
  });
});

describe("getFileBlock — split mode", () => {
  it("emits content-split rows count matching splitRows length", () => {
    const h1 = hunk({
      lines: [
        line({ kind: "del", old_num: 1, text: "a" }),
        line({ kind: "add", new_num: 1, text: "A" }),
        line({ kind: "context", old_num: 2, new_num: 2, text: "b" }),
      ],
    });
    const f = file({ path: "a.ts", hunks: [h1] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi(), { viewMode: "split" }));
    const contentSplitRows = block.rows.filter((r) => r.type === "content-split");
    expect(contentSplitRows).toHaveLength(2);
    const hunkRows = block.splitRowsByHunk[0];
    expect(hunkRows).toHaveLength(2);
    expect(hunkRows[0].left?.text).toBe("a");
    expect(hunkRows[0].right?.text).toBe("A");
    expect(hunkRows[1].left?.text).toBe("b");
    expect(hunkRows[1].right?.text).toBe("b");
  });

  it("places a LEFT thread using old_num when split context old and new numbers differ", () => {
    const t = thread("t-left", "a.ts", 5, { side: "LEFT" });
    const h = hunk({
      old_start: 5,
      old_count: 1,
      new_start: 20,
      new_count: 1,
      lines: [line({ kind: "context", old_num: 5, new_num: 20, text: "keep" })],
      threads: [t],
    });
    const f = file({ path: "a.ts", hunks: [h] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi([t]), { viewMode: "split" }));
    const splitIdx = block.rows.findIndex((r) => r.type === "content-split");
    expect(splitIdx).toBe(2);
    expect(block.rows[splitIdx + 1]?.type).toBe("inline-thread");
    if (block.rows[splitIdx + 1]?.type === "inline-thread") {
      expect(block.rows[splitIdx + 1].threadId).toBe("t-left");
    }
    expect(block.rows.some((r) => r.type === "fallback-thread")).toBe(false);
  });
});

describe("getFileBlock — bypass cases", () => {
  it("lazy-stub file emits exactly file-header + lazy-stub", () => {
    const f = file({
      path: "big.ts",
      hunks: [],
      is_lazy_stub: true,
      additions: 50,
      deletions: 20,
    });
    const block = getFileBlock(mkInputs(f, [f], emptyAi()));
    expect(block.rows.length).toBe(2);
    expect(block.rows[0].type).toBe("file-header");
    expect(block.rows[1].type).toBe("lazy-stub");
    const expectedStub = estimateLazyStubHeight(f);
    expect(block.totalHeight).toBe(FILE_HEADER_HEIGHT + expectedStub);
  });

  it("compacted file emits exactly file-header + compacted-stub", () => {
    const f = file({ path: "p.lock", hunks: [], compacted: true });
    const block = getFileBlock(mkInputs(f, [f], emptyAi()));
    expect(block.rows.length).toBe(2);
    expect(block.rows[1].type).toBe("compacted-stub");
    expect(block.totalHeight).toBe(FILE_HEADER_HEIGHT + COMPACTED_STUB_HEIGHT);
  });

  it("no-changes file emits exactly file-header + no-changes", () => {
    const f = file({ path: "empty.ts", hunks: [] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi()));
    expect(block.rows.length).toBe(2);
    expect(block.rows[1].type).toBe("no-changes");
    expect(block.totalHeight).toBe(FILE_HEADER_HEIGHT + NO_CHANGES_HEIGHT);
  });

  it("no-changes row flags a pure rename so the UI can label it", () => {
    const renamed = file({ path: "moved.ts", hunks: [], status: "renamed" });
    const renamedRow = getFileBlock(mkInputs(renamed, [renamed], emptyAi())).rows[1];
    if (renamedRow.type !== "no-changes") throw new Error(`expected no-changes, got ${renamedRow.type}`);
    expect(renamedRow.renamed).toBe(true);

    const modified = file({ path: "empty.ts", hunks: [], status: "modified" });
    const modifiedRow = getFileBlock(mkInputs(modified, [modified], emptyAi())).rows[1];
    if (modifiedRow.type !== "no-changes") throw new Error(`expected no-changes, got ${modifiedRow.type}`);
    expect(modifiedRow.renamed).toBe(false);
  });
});

describe("getFileBlock — file header identity (ADR 0013)", () => {
  const ctx = (path: string) =>
    hunk({ lines: [line({ kind: "context", old_num: 1, new_num: 1, text: path })] });

  it("carries rename, similarity, kind and new-ness on the header row", () => {
    const f = file({
      path: "tests/new_name.test.ts",
      hunks: [ctx("hdr-a")],
      status: "renamed",
      old_path: "tests/old_name.test.ts",
      similarity: 92,
      kind: "test",
      cache_key: "hdr-a#0",
    });
    const header = getFileBlock(mkInputs(f, [f], emptyAi())).rows[0];
    if (header.type !== "file-header") throw new Error(`expected file-header, got ${header.type}`);
    expect(header.oldPath).toBe("tests/old_name.test.ts");
    expect(header.similarity).toBe(92);
    expect(header.kind).toBe("test");
    expect(header.isNew).toBe(false);

    const added = file({ path: "fresh.ts", hunks: [ctx("hdr-b")], status: "added", cache_key: "hdr-b#0" });
    const addedHeader = getFileBlock(mkInputs(added, [added], emptyAi())).rows[0];
    if (addedHeader.type !== "file-header") throw new Error(`expected file-header, got ${addedHeader.type}`);
    expect(addedHeader.isNew).toBe(true);
    expect(addedHeader.oldPath).toBeNull();
    expect(addedHeader.kind).toBeNull();
  });

  it("carries the rename source on the no-changes row", () => {
    const f = file({
      path: "b/moved.ts",
      hunks: [],
      status: "renamed",
      old_path: "a/moved.ts",
      similarity: 100,
    });
    const row = getFileBlock(mkInputs(f, [f], emptyAi())).rows[1];
    if (row.type !== "no-changes") throw new Error(`expected no-changes, got ${row.type}`);
    expect(row.renamed).toBe(true);
    expect(row.oldPath).toBe("a/moved.ts");
    expect(row.similarity).toBe(100);
  });

  it("toggling only reviewed is a block-cache hit", () => {
    const base = { path: "hdr/reviewed.ts", hunks: [ctx("hdr-c")], cache_key: "hdr-c#0", old_path: "hdr/was.ts", status: "renamed" as const };
    const a = file({ ...base, reviewed: false });
    const b = file({ ...base, reviewed: true });
    const first = getFileBlock(mkInputs(a, [a], emptyAi()));
    expect(getFileBlock(mkInputs(b, [b], emptyAi()))).toBe(first);
  });

  it("changing old_path or kind rebuilds the block", () => {
    const base = { path: "hdr/rebuild.ts", hunks: [ctx("hdr-d")], cache_key: "hdr-d#0", status: "renamed" as const };
    const first = getFileBlock(mkInputs(file({ ...base, old_path: "hdr/one.ts" }), [], emptyAi()));
    const moved = getFileBlock(mkInputs(file({ ...base, old_path: "hdr/two.ts" }), [], emptyAi()));
    expect(moved).not.toBe(first);
    const movedHeader = moved.rows[0];
    if (movedHeader.type !== "file-header") throw new Error(`expected file-header, got ${movedHeader.type}`);
    expect(movedHeader.oldPath).toBe("hdr/two.ts");

    const asTest = getFileBlock(mkInputs(file({ ...base, old_path: "hdr/two.ts", kind: "test" }), [], emptyAi()));
    expect(asTest).not.toBe(moved);
    const testHeader = asTest.rows[0];
    if (testHeader.type !== "file-header") throw new Error(`expected file-header, got ${testHeader.type}`);
    expect(testHeader.kind).toBe("test");
  });
});

describe("getFileBlock — thread/finding injection", () => {
  it("inline-thread appears immediately after content row for anchor line", () => {
    const t = thread("t1", "a.ts", 2);
    const h1 = hunk({
      header: "@@ -1,3 +1,3 @@",
      old_start: 1,
      old_count: 3,
      new_start: 1,
      new_count: 3,
      lines: [
        line({ kind: "context", old_num: 1, new_num: 1 }),
        line({ kind: "context", old_num: 2, new_num: 2 }),
        line({ kind: "context", old_num: 3, new_num: 3 }),
      ],
      threads: [t],
    });
    const f = file({ path: "a.ts", hunks: [h1] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi([t])));
    expect(block.rows[3].type).toBe("content-unified");
    expect(block.rows[4].type).toBe("inline-thread");
    if (block.rows[4].type === "inline-thread") {
      expect(block.rows[4].identity).toBe("it:t1");
      expect(block.rows[4].threadId).toBe("t1");
    }
    expect(block.rows[5].type).toBe("content-unified");
  });

  it("inline-thread appears after line_end for multi-line anchor", () => {
    const t = thread("t-range", "a.ts", 2, { line_end: 3 });
    const h1 = hunk({
      header: "@@ -1,3 +1,3 @@",
      old_start: 1,
      old_count: 3,
      new_start: 1,
      new_count: 3,
      lines: [
        line({ kind: "context", old_num: 1, new_num: 1 }),
        line({ kind: "context", old_num: 2, new_num: 2 }),
        line({ kind: "context", old_num: 3, new_num: 3 }),
      ],
      threads: [t],
    });
    const f = file({ path: "a.ts", hunks: [h1] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi([t])));
    expect(block.rows[3].type).toBe("content-unified");
    expect(block.rows[4].type).toBe("content-unified");
    expect(block.rows[5].type).toBe("inline-thread");
    if (block.rows[5].type === "inline-thread") {
      expect(block.rows[5].threadId).toBe("t-range");
    }
  });

  it("inline-finding appears immediately after content row for anchor line", () => {
    const fnd = finding("f1", "a.ts", 2);
    const h1 = hunk({
      old_start: 1,
      old_count: 3,
      new_start: 1,
      new_count: 3,
      lines: [
        line({ kind: "context", old_num: 1, new_num: 1 }),
        line({ kind: "context", old_num: 2, new_num: 2 }),
        line({ kind: "context", old_num: 3, new_num: 3 }),
      ],
    });
    const f = file({ path: "a.ts", hunks: [h1] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi([], [fnd])));
    expect(block.rows[3].type).toBe("content-unified");
    expect(block.rows[4].type).toBe("inline-finding");
    if (block.rows[4].type === "inline-finding") {
      expect(block.rows[4].findingId).toBe("f1");
    }
  });

  it("hunk-level finding (no line anchor) appears as fallback-finding after content rows", () => {
    const fnd = finding("f1", "a.ts", null, { hunk_index: 0 });
    const h1 = hunk({
      old_start: 1,
      old_count: 2,
      new_start: 1,
      new_count: 2,
      lines: [
        line({ kind: "context", old_num: 1, new_num: 1 }),
        line({ kind: "context", old_num: 2, new_num: 2 }),
      ],
    });
    const f = file({ path: "a.ts", hunks: [h1] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi([], [fnd])));
    expect(block.rows[block.rows.length - 1].type).toBe("fallback-finding");
  });

  it("fallback thread (line not rendered) appears as fallback-thread at hunk footer", () => {
    const t = thread("t1", "a.ts", 99);
    const h1 = hunk({
      old_start: 1,
      old_count: 2,
      new_start: 1,
      new_count: 2,
      lines: [
        line({ kind: "context", old_num: 1, new_num: 1 }),
        line({ kind: "context", old_num: 2, new_num: 2 }),
      ],
      threads: [t],
    });
    const f = file({ path: "a.ts", hunks: [h1] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi([t])));
    const last = block.rows[block.rows.length - 1];
    expect(last.type).toBe("fallback-thread");
    if (last.type === "fallback-thread") {
      expect(last.threadId).toBe("t1");
    }
  });

  it("does not also fallback-render a thread already inline on an earlier hunk", () => {
    // A lined comment must attach to one hunk — the one containing the
    // new-side line, not also a later hunk whose old-side range happens to
    // include that number. Attaching to both renders it inline on the real
    // line and again as a fallback at end of file.
    const t = thread("t1", "pipeline.py", 222);
    const h0 = hunk({
      header: "@@ -140,20 +218,20 @@",
      old_start: 140,
      old_count: 20,
      new_start: 218,
      new_count: 20,
      lines: [
        line({ kind: "add", old_num: null, new_num: 222, text: "count_over_time" }),
      ],
      threads: [t],
    });
    const h1 = hunk({
      header: "@@ -200,50 +250,26 @@",
      old_start: 200,
      old_count: 50,
      new_start: 250,
      new_count: 26,
      lines: [
        line({ kind: "add", old_num: null, new_num: 265, text: "def run_time_series" }),
      ],
      threads: [t],
    });
    const f = file({ path: "pipeline.py", hunks: [h0, h1] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi([t])));
    const threadRows = block.rows.filter(
      (r) => r.type === "inline-thread" || r.type === "fallback-thread",
    );
    expect(threadRows).toHaveLength(1);
    expect(threadRows[0].type).toBe("inline-thread");
    if (threadRows[0].type === "inline-thread") {
      expect(threadRows[0].threadId).toBe("t1");
    }
  });

  it("still fallback-renders a last-hunk thread whose line number exists earlier in the file", () => {
    const t = thread("t1", "pipeline.py", 222);
    const h0 = hunk({
      header: "@@ -140,20 +218,20 @@",
      old_start: 140,
      old_count: 20,
      new_start: 218,
      new_count: 20,
      lines: [
        line({ kind: "add", old_num: null, new_num: 222, text: "count_over_time" }),
      ],
    });
    const h1 = hunk({
      header: "@@ -200,50 +250,26 @@",
      old_start: 200,
      old_count: 50,
      new_start: 250,
      new_count: 26,
      lines: [
        line({ kind: "add", old_num: null, new_num: 265, text: "def run_time_series" }),
      ],
      threads: [t],
    });
    const f = file({ path: "pipeline.py", hunks: [h0, h1] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi([t])));
    const threadRows = block.rows.filter(
      (r) => r.type === "inline-thread" || r.type === "fallback-thread",
    );
    expect(threadRows).toHaveLength(1);
    expect(threadRows[0].type).toBe("fallback-thread");
    if (threadRows[0].type === "fallback-thread") {
      expect(threadRows[0].threadId).toBe("t1");
    }
  });

  it("places a LEFT thread on the delete row of a modify hunk, not the add row", () => {
    const t = thread("t-left", "a.ts", 10, { side: "LEFT" });
    const h = hunk({
      old_start: 10,
      old_count: 1,
      new_start: 10,
      new_count: 1,
      lines: [
        line({ kind: "del", old_num: 10, new_num: null, text: "old" }),
        line({ kind: "add", old_num: null, new_num: 10, text: "new" }),
      ],
      threads: [t],
    });
    const f = file({ path: "a.ts", hunks: [h] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi([t])));
    const contentIdx = block.rows.findIndex((r) => r.type === "content-unified");
    expect(contentIdx).toBeGreaterThanOrEqual(0);
    expect(block.rows[contentIdx + 1]?.type).toBe("inline-thread");
    if (block.rows[contentIdx + 1]?.type === "inline-thread") {
      expect(block.rows[contentIdx + 1].threadId).toBe("t-left");
    }
    const laterContent = block.rows.slice(contentIdx + 2).find((r) => r.type === "content-unified");
    expect(laterContent).toBeDefined();
    const threadRows = block.rows.filter(
      (r) => r.type === "inline-thread" || r.type === "fallback-thread",
    );
    expect(threadRows).toHaveLength(1);
  });
});

describe("getFileBlock — geometry & invariants", () => {
  it("sum of heights equals totalHeight; cumulativeOffsets length = rows + 1", () => {
    const h1 = hunk({
      lines: [
        line({ kind: "context", old_num: 1, new_num: 1 }),
        line({ kind: "context", old_num: 2, new_num: 2 }),
      ],
    });
    const f = file({ path: "a.ts", hunks: [h1] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi()));
    const sum = block.rows.reduce((acc, r) => acc + r.height, 0);
    expect(sum).toBe(block.totalHeight);
    expect(block.cumulativeOffsets.length).toBe(block.rows.length + 1);
    expect(block.cumulativeOffsets[block.rows.length]).toBe(block.totalHeight);
    expect(block.cumulativeOffsets[0]).toBe(0);
  });

  it("file-header is row 0", () => {
    const f = file({ path: "a.ts", hunks: [] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi()));
    expect(block.rows[0].type).toBe("file-header");
  });

  it("file-header sourceIndex matches FileView.source_index, not the display order", () => {
    // Tree order: nested file first; backend path sort would put baz first.
    const nested = file({ path: "src/foo/bar.ts", hunks: [], source_index: 1 });
    const flat = file({ path: "src/baz.ts", hunks: [], source_index: 0 });
    const treeOrdered = [nested, flat];
    const blockNested = getFileBlock(mkInputs(nested, treeOrdered, emptyAi()));
    const header = blockNested.rows[0];
    expect(header.type).toBe("file-header");
    if (header.type === "file-header") {
      expect(header.sourceIndex).toBe(1);
    }
  });

  it("a cached block takes the file's new source index", () => {
    const stub = { path: "b.png", hunks: [], is_lazy_stub: true };
    const alone = file({ ...stub, source_index: 0 });
    getFileBlock(mkInputs(alone, [alone], emptyAi()));
    const a = file({ path: "a.ts", hunks: [], source_index: 0 });
    const b = file({ ...stub, source_index: 1 });
    const block = getFileBlock(mkInputs(b, [a, b], emptyAi()));
    const lazy = block.rows.find((row) => row.type === "lazy-stub");
    expect(lazy?.type === "lazy-stub" && lazy.sourceIndex).toBe(1);
  });

  it("identities are unique within the block", () => {
    const t = thread("t1", "a.ts", 1);
    const fnd = finding("f1", "a.ts", 2);
    const h1 = hunk({
      old_start: 1,
      old_count: 2,
      new_start: 1,
      new_count: 2,
      lines: [
        line({ kind: "context", old_num: 1, new_num: 1 }),
        line({ kind: "context", old_num: 2, new_num: 2 }),
      ],
      threads: [t],
    });
    const f = file({ path: "a.ts", hunks: [h1] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi([t], [fnd])));
    const ids = block.rows.map((r) => r.identity);
    expect(new Set(ids).size).toBe(ids.length);
  });
});

describe("getFileBlock — caching", () => {
  it("returns same object on repeat call with same inputs", () => {
    const h1 = hunk({
      lines: [line({ kind: "context", old_num: 1, new_num: 1 })],
    });
    const f = file({ path: "a.ts", hunks: [h1] });
    const inputs = mkInputs(f, [f], emptyAi());
    const a = getFileBlock(inputs);
    const b = getFileBlock(inputs);
    expect(a).toBe(b);
  });

  it("unified vs split produce different blocks for same file", () => {
    const h1 = hunk({
      lines: [
        line({ kind: "del", old_num: 1, text: "a" }),
        line({ kind: "add", new_num: 1, text: "A" }),
      ],
    });
    const f = file({ path: "a.ts", hunks: [h1] });
    const u = getFileBlock(mkInputs(f, [f], emptyAi(), { viewMode: "unified" }));
    const s = getFileBlock(mkInputs(f, [f], emptyAi(), { viewMode: "split" }));
    expect(u).not.toBe(s);
    expect(u.modelKey).not.toBe(s.modelKey);
  });

  it("busts cache when cache_key or hunk lines change on same file object", () => {
    const f = file({
      path: "a.ts",
      cache_key: "k1",
      hunks: [hunk({ lines: [line({ kind: "context", old_num: 1, new_num: 1 })] })],
    });
    const a = getFileBlock(mkInputs(f, [f], emptyAi()));
    f.cache_key = "k2";
    f.hunks = [
      hunk({
        lines: [
          line({ kind: "context", old_num: 1, new_num: 1 }),
          line({ kind: "add", new_num: 2, text: "x" }),
        ],
      }),
    ];
    const b = getFileBlock(mkInputs(f, [f], emptyAi()));
    expect(a).not.toBe(b);
    expect(a.rows.length).toBe(3);
    expect(b.rows.length).toBe(4);
  });

  it("changing commentVisibility busts the cache", () => {
    const h1 = hunk({
      lines: [line({ kind: "context", old_num: 1, new_num: 1 })],
    });
    const f = file({ path: "a.ts", hunks: [h1] });
    const a = getFileBlock(mkInputs(f, [f], emptyAi(), { viewMode: "unified", vis: VIS_DEFAULT }));
    const visHide: CommentVisibility = { ...VIS_DEFAULT, hideAll: true };
    const b = getFileBlock(mkInputs(f, [f], emptyAi(), { viewMode: "unified", vis: visHide }));
    expect(a).not.toBe(b);
    expect(a.modelKey).not.toBe(b.modelKey);
  });

  it("a new thread on one file does not rebuild an unrelated file's block", () => {
    const untouched = file({
      path: "keep.ts",
      cache_key: "keep",
      hunks: [hunk({ lines: [line({ kind: "context", old_num: 1, new_num: 1, text: "k" })] })],
    });
    const target = file({
      path: "edit.ts",
      cache_key: "edit",
      hunks: [
        hunk({
          lines: [line({ kind: "add", new_num: 2, text: "x" })],
        }),
      ],
    });
    const before = getFileBlock(
      mkInputs(untouched, [untouched, target], emptyAi()),
    );

    const t = thread("c-new", "edit.ts", 2);
    target.hunks[0].threads = [t];
    const afterUntouched = getFileBlock(
      mkInputs(untouched, [untouched, target], emptyAi([t])),
    );
    const afterTarget = getFileBlock(
      mkInputs(target, [untouched, target], emptyAi([t])),
    );

    expect(afterUntouched).toBe(before);
    expect(afterUntouched.modelKey).toBe(before.modelKey);
    expect(afterTarget.rows[3]?.type).toBe("inline-thread");
    if (afterTarget.rows[3]?.type === "inline-thread") {
      expect(afterTarget.rows[3].threadId).toBe("c-new");
    }
  });

  it("editing a thread body busts that file's block cache", () => {
    const t = thread("t1", "a.ts", 1, { root: { id: "t1-root", author: "me", kind: "you", timestamp: "", body_markdown: "short" } });
    const h1 = hunk({
      lines: [line({ kind: "context", old_num: 1, new_num: 1, text: "a" })],
      threads: [t],
    });
    const f = file({ path: "a.ts", cache_key: "a", hunks: [h1] });
    const before = getFileBlock(mkInputs(f, [f], emptyAi([t])));
    const edited = thread("t1", "a.ts", 1, {
      root: { id: "t1-root", author: "me", kind: "you", timestamp: "", body_markdown: "a much longer comment that wraps" },
    });
    h1.threads = [edited];
    const after = getFileBlock(mkInputs(f, [f], emptyAi([edited])));
    expect(after).not.toBe(before);
    expect(after.modelKey).not.toBe(before.modelKey);
  });

  it("relocating a thread or changing its side busts that file's block cache", () => {
    const t = thread("t1", "a.ts", 1, { side: "RIGHT" });
    const h1 = hunk({
      lines: [
        line({ kind: "context", old_num: 1, new_num: 1, text: "a" }),
        line({ kind: "add", old_num: null, new_num: 2, text: "b" }),
      ],
      threads: [t],
    });
    const f = file({ path: "a.ts", cache_key: "a", hunks: [h1] });
    const before = getFileBlock(mkInputs(f, [f], emptyAi([t])));
    const moved = thread("t1", "a.ts", 2, { side: "RIGHT" });
    h1.threads = [moved];
    const afterMove = getFileBlock(mkInputs(f, [f], emptyAi([moved])));
    expect(afterMove.modelKey).not.toBe(before.modelKey);
    const flipped = thread("t1", "a.ts", 1, { side: "LEFT" });
    h1.threads = [flipped];
    const afterSide = getFileBlock(mkInputs(f, [f], emptyAi([flipped])));
    expect(afterSide.modelKey).not.toBe(before.modelKey);
  });
});

import { buildAnnotationIndex as _build } from "./diffAnnotations";
import type { Ai, FileView as _FS } from "./pageTypes";

function mkCross(
  files: FileView[],
  ai: Ai,
  opts: {
    viewMode?: "unified" | "split";
    vis?: CommentVisibility;
    mode?: string;
    snapshotKey?: string;
    previewPaths?: ReadonlySet<string>;
    sidePaths?: ReadonlySet<string>;
    sideWrapCols?: number | null;
    pillarHeaders?: readonly PillarHeaderSpec[];
  } = {},
) {
  const viewMode = opts.viewMode ?? "unified";
  const vis = opts.vis ?? VIS_DEFAULT;
  const mode = opts.mode ?? "branch";
  const snapshotKey = opts.snapshotKey ?? "tab:branch:main:feat";
  return getCrossFileModel({
    files,
    viewMode,
    mode,
    annotationIndex: _build(ai, files, mode, vis),
    commentVisibility: vis,
    snapshotKey,
    previewPaths: opts.previewPaths,
    sidePaths: opts.sidePaths,
    sideWrapCols: opts.sideWrapCols,
    pillarHeaders: opts.pillarHeaders,
  });
}

function makeSimpleFile(path: string, ctxLines = 2): FileView {
  const lines: Line[] = [];
  for (let i = 1; i <= ctxLines; i++) {
    lines.push(line({ kind: "context", old_num: i, new_num: i, text: `${path}-${i}` }));
  }
  return file({ path, hunks: [hunk({ lines })] });
}

describe("escalated finding navigation", () => {
  for (const mode of ["branch", "pr"]) {
    it(`places an unanchored escalation once in ${mode}, including files with no hunks`, () => {
      const files = [
        file({ path: `${mode}-multi.ts`, hunks: [hunk({ lines: [] }), hunk({ lines: [] })] }),
        file({ path: `${mode}-empty.ts`, hunks: [] }),
      ];
      const findings = files.map((f) => finding(`escalation-${f.path}`, f.path, null, {
        confidence: "informational", arbiter_verdict: "escalated",
      }));
      const ai = emptyAi([], findings);
      const visible = findingsForDiff(ai, { showResolved: false, minTrust: "confirmed" });
      const model = mkCross(files, { ...ai, findings: visible }, { mode });
      for (const f of findings) {
        const rows = model.rows.filter((r) => r.type === "fallback-finding" && r.findingId === f.id);
        expect(rows).toHaveLength(1);
        expect(model.findingRowIndex(f.id)).toBe(model.rows.indexOf(rows[0]));
      }
    });
  }

  it("invalidates the file block when an unanchored finding becomes escalated", () => {
    const f = makeSimpleFile("escalation-cache.ts");
    const original = finding("cache-finding", f.path, null, { confidence: "informational" });
    const before = mkCross([f], emptyAi([], [original]));
    expect(before.findingRowIndex(original.id)).toBeNull();
    const after = mkCross([f], emptyAi([], [{ ...original, arbiter_verdict: "escalated" }]));
    expect(after.findingRowIndex(original.id)).not.toBeNull();
  });

  it("places each escalation whose line or hunk is outside the rendered diff once", () => {
    const files = [makeSimpleFile("outside.ts"), makeSimpleFile("bad-hunk.ts"), file({ path: "no-hunks.ts", hunks: [] })];
    const findings = [
      finding("outside", files[0].path, 99, { arbiter_verdict: "escalated", confidence: "informational" }),
      finding("bad-hunk", files[1].path, 1, { hunk_index: 5, arbiter_verdict: "escalated", confidence: "informational" }),
      finding("no-hunks", files[2].path, 1, { arbiter_verdict: "escalated", confidence: "informational" }),
      finding("in-hunk", files[0].path, 1, { arbiter_verdict: "escalated", confidence: "informational" }),
    ];
    const ai = emptyAi([], findings);
    const visible = findingsForDiff(ai, { showResolved: false, minTrust: "confirmed" });
    const model = mkCross(files, { ...ai, findings: visible });
    for (const f of findings) {
      const rows = model.rows.filter((r) => (r.type === "fallback-finding" || r.type === "inline-finding") && r.findingId === f.id);
      expect(rows).toHaveLength(1);
      expect(model.findingRowIndex(f.id)).toBe(model.rows.indexOf(rows[0]));
    }
  });

  it("rebuilds the file block when an escalation anchor changes", () => {
    const f = makeSimpleFile("anchor-cache.ts");
    const original = finding("anchor-cache", f.path, 1, { arbiter_verdict: "escalated" });
    const before = mkCross([f], emptyAi([], [original]));
    expect(before.rows[before.findingRowIndex(original.id)!].type).toBe("inline-finding");
    const after = mkCross([f], emptyAi([], [{ ...original, line: 99 }]));
    expect(after.rows[after.findingRowIndex(original.id)!].type).toBe("fallback-finding");
  });

  it("indexes a hunk-only escalation below the confidence gate for navigation", () => {
    const f = makeSimpleFile("a.ts");
    const escalation = finding("escalation", "a.ts", null, {
      hunk_index: 0, confidence: "informational", arbiter_verdict: "escalated",
    });
    const ai = emptyAi([], [escalation]);
    const visible = findingsForDiff(ai, { showResolved: false, minTrust: "confirmed" });
    const model = mkCross([f], { ...ai, findings: visible }, { mode: "pr" });
    const index = model.findingRowIndex("escalation");
    expect(index).not.toBeNull();
    expect(model.rows[index!].type).toBe("fallback-finding");
  });
});

describe("document preview rows", () => {
  for (const viewMode of ["unified", "split"] as const) {
    it(`replaces only the selected file body in ${viewMode}`, () => {
      const doc = makeSimpleFile("readme.md");
      const raw = makeSimpleFile("code.ts");
      const model = mkCross([doc, raw], emptyAi(), {
        viewMode,
        previewPaths: new Set([doc.path]),
      });
      expect(model.rows.filter((r) => r.filePath === doc.path).map((r) => r.type))
        .toEqual(["file-header", "document-preview"]);
      expect(model.rows.filter((r) => r.filePath === raw.path).map((r) => r.type))
        .toEqual(["file-header", "hunk-header", `content-${viewMode}`, `content-${viewMode}`]);
      expect(model.maxColsByFile.get(doc.path)).toEqual({ all: 0, left: 0, right: 0 });
      expect(model.maxColsByFile.get(raw.path)?.all).toBeGreaterThan(0);
      expect(model.hunkStartRow.get(doc.path)).toEqual([]);
      expect(rowLineOnSide(model.rows[1], doc, undefined, "new")).toBeNull();
    });
  }

  it("keeps the preview header when collapsed and restores its body when expanded", () => {
    const doc = makeSimpleFile("collapse.md");
    const raw = makeSimpleFile("collapse.ts");
    const model = mkCross([doc, raw], emptyAi(), { previewPaths: new Set([doc.path]) });
    const collapsed = applyCollapsedFiles(model, new Set([doc.path]));
    expect(collapsed.rows.filter((r) => r.filePath === doc.path).map((r) => r.type))
      .toEqual(["file-header"]);
    expect(collapsed.totalHeight).toBe(model.totalHeight - DOCUMENT_PREVIEW_HEIGHT);
    expect(collapsed.fileStartRow.get(raw.path)).toBe(1);
    expect(applyCollapsedFiles(model, new Set()).rows[1].type).toBe("document-preview");
  });

  it("uses the preview row in cumulative offsets and virtual window geometry", () => {
    const doc = makeSimpleFile("geometry.md");
    const raw = makeSimpleFile("geometry.ts");
    const model = mkCross([doc, raw], emptyAi(), { previewPaths: new Set([doc.path]) });
    const nextHeader = FILE_HEADER_HEIGHT + DOCUMENT_PREVIEW_HEIGHT;
    expect(model.cumulativeOffsets.slice(0, 3)).toEqual([0, FILE_HEADER_HEIGHT, nextHeader]);
    expect(rowIndexAtOffset({ ...model, rowCount: model.rows.length }, nextHeader - 1)).toBe(1);
    expect(rowIndexAtOffset({ ...model, rowCount: model.rows.length }, nextHeader)).toBe(2);
    expect(windowFromScrollVariable(model.cumulativeOffsets, model.totalHeight,
      FILE_HEADER_HEIGHT, DOCUMENT_PREVIEW_HEIGHT, { overscan: 0 })).toEqual({
      start: 1, end: 2, paddingTop: FILE_HEADER_HEIGHT,
      paddingBottom: model.totalHeight - nextHeader,
    });
    expect(model.rowFile.slice(0, 3)).toEqual(new Uint32Array([0, 0, 1]));
  });

  it("invalidates preview geometry when complete content changes with unchanged hunks", () => {
    const doc = file({ ...makeSimpleFile("content.md"), preview_key: "blob-a" });
    const opts = { previewPaths: new Set([doc.path]) };
    const first = mkCross([doc], emptyAi(), opts);
    const refreshed = mkCross([{ ...doc, preview_key: "blob-b" }], emptyAi(), opts);
    expect(refreshed.identity).not.toBe(first.identity);
    expect(refreshed.rows[1].identity).not.toBe(first.rows[1].identity);
    expect(mkCross([doc], emptyAi()).rows.some((r) => r.type === "document-preview")).toBe(false);
  });

  it("replaces unloaded and compacted bodies without loading hunks", () => {
    for (const extra of [{ is_lazy_stub: true }, { compacted: true }]) {
      const doc = file({ path: `stub-${JSON.stringify(extra)}.md`, hunks: [], ...extra });
      const model = mkCross([doc], emptyAi(), { previewPaths: new Set([doc.path]) });
      expect(model.rows.map((r) => r.type)).toEqual(["file-header", "document-preview"]);
    }
  });
});

describe("image preview rows", () => {
  const types = (f: FileView) => mkCross([f], emptyAi()).rows.map((r) => r.type);

  it("replaces no-changes for a hunkless image the backend can serve", () => {
    const png = file({ path: "assets/logo.PNG", hunks: [], preview_key: "blob-a" });
    const block = getFileBlock(mkInputs(png, [png], emptyAi()));
    expect(block.rows.map((r) => r.type)).toEqual(["file-header", "image-preview"]);
    expect(block.totalHeight).toBe(FILE_HEADER_HEIGHT + IMAGE_PREVIEW_HEIGHT);
    expect(types({ ...png, preview_key: undefined })).toEqual(["file-header", "no-changes"]);
    expect(types({ ...png, preview_key: "" })).toEqual(["file-header", "no-changes"]);
  });

  it("puts the image above an SVG's text hunks", () => {
    const svg = file({ ...makeSimpleFile("icon.svg"), preview_key: "blob-a" });
    const model = mkCross([svg], emptyAi());
    expect(model.rows.map((r) => r.type))
      .toEqual(["file-header", "image-preview", "hunk-header", "content-unified", "content-unified"]);
    expect(model.hunkStartRow.get(svg.path)).toEqual([2]);
  });

  it("keeps lazy and compacted stubs for images", () => {
    const loaded = file({ path: "loaded.png", hunks: [], preview_key: "blob-a" });
    expect(types(loaded)).toEqual(["file-header", "image-preview"]);
    expect(types({ ...loaded, path: "lazy.png", is_lazy_stub: true })).toEqual(["file-header", "lazy-stub"]);
    expect(types({ ...loaded, path: "packed.png", compacted: true })).toEqual(["file-header", "compacted-stub"]);
  });

  it("never gives a document an image row", () => {
    const svg = file({ ...makeSimpleFile("doc.svg"), preview_key: "blob-a" });
    const md = file({ ...makeSimpleFile("readme.md"), preview_key: "blob-a" });
    const model = mkCross([svg, md], emptyAi());
    expect(model.rows.filter((r) => r.type === "image-preview").map((r) => r.filePath)).toEqual([svg.path]);
    const previewed = mkCross([md], emptyAi(), { previewPaths: new Set([md.path]) });
    expect(previewed.rows.map((r) => r.type)).toEqual(["file-header", "document-preview"]);
  });

  it("remounts the image when its content changes under the same cache key", () => {
    const png = file({ path: "content.png", hunks: [], preview_key: "blob-a" });
    const first = mkCross([png], emptyAi());
    const refreshed = mkCross([{ ...png, preview_key: "blob-b" }], emptyAi());
    expect(refreshed.rows[1].identity).not.toBe(first.rows[1].identity);
  });
});

describe("getCrossFileModel — concatenation & layout", () => {
  it("rows = file0 ++ file1 ++ file2 in order", () => {
    const f0 = makeSimpleFile("a.ts", 1);
    const f1 = makeSimpleFile("b.ts", 2);
    const f2 = makeSimpleFile("c.ts", 3);
    const ai = emptyAi();
    const m = mkCross([f0, f1, f2], ai, { snapshotKey: "s1" });
    const b0 = getFileBlock(mkInputs(f0, [f0, f1, f2], ai));
    const b1 = getFileBlock(mkInputs(f1, [f0, f1, f2], ai));
    const b2 = getFileBlock(mkInputs(f2, [f0, f1, f2], ai));
    expect(m.rows.length).toBe(b0.rows.length + b1.rows.length + b2.rows.length);
    expect(m.rows[0]).toBe(b0.rows[0]);
    expect(m.rows[b0.rows.length]).toBe(b1.rows[0]);
    expect(m.rows[b0.rows.length + b1.rows.length]).toBe(b2.rows[0]);
  });

  it("fileStartRow points at file-header for each file", () => {
    const f0 = makeSimpleFile("a.ts", 1);
    const f1 = makeSimpleFile("b.ts", 2);
    const m = mkCross([f0, f1], emptyAi(), { snapshotKey: "s2" });
    const s0 = m.fileStartRow.get("a.ts")!;
    const s1 = m.fileStartRow.get("b.ts")!;
    expect(m.rows[s0].type).toBe("file-header");
    expect(m.rows[s1].type).toBe("file-header");
    if (m.rows[s0].type === "file-header") expect(m.rows[s0].filePath).toBe("a.ts");
    if (m.rows[s1].type === "file-header") expect(m.rows[s1].filePath).toBe("b.ts");
  });

  it("rowFile[i] is the file index for each row", () => {
    const f0 = makeSimpleFile("a.ts", 1);
    const f1 = makeSimpleFile("b.ts", 2);
    const m = mkCross([f0, f1], emptyAi(), { snapshotKey: "s3" });
    const start1 = m.fileStartRow.get("b.ts")!;
    for (let i = 0; i < start1; i++) expect(m.rowFile[i]).toBe(0);
    for (let i = start1; i < m.rows.length; i++) expect(m.rowFile[i]).toBe(1);
  });

  it("totalHeight equals sum of per-file block totals; cumulativeOffsets length = rows + 1", () => {
    const f0 = makeSimpleFile("a.ts", 1);
    const f1 = makeSimpleFile("b.ts", 3);
    const ai = emptyAi();
    const m = mkCross([f0, f1], ai, { snapshotKey: "s4" });
    const b0 = getFileBlock(mkInputs(f0, [f0, f1], ai));
    const b1 = getFileBlock(mkInputs(f1, [f0, f1], ai));
    expect(m.totalHeight).toBe(b0.totalHeight + b1.totalHeight);
    expect(m.cumulativeOffsets.length).toBe(m.rows.length + 1);
    expect(m.cumulativeOffsets[m.rows.length]).toBe(m.totalHeight);
  });

  it("empty files list returns empty model with cumulativeOffsets=[0]", () => {
    const m = mkCross([], emptyAi(), { snapshotKey: "empty" });
    expect(m.rows.length).toBe(0);
    expect(m.totalHeight).toBe(0);
    expect(m.cumulativeOffsets).toEqual([0]);
    expect(m.threadRowIndex("x")).toBeNull();
    expect(m.findingRowIndex("x")).toBeNull();
  });
});

describe("getCrossFileModel — identity & cache invalidation", () => {
  const headerOf = (model: ReturnType<typeof mkCross>, path: string) => model.rows[model.fileStartRow.get(path) ?? -1];

  it("a Tour reorders the diff's files without rebuilding their blocks", () => {
    const a = makeSimpleFile("tour-share-a.ts");
    const b = makeSimpleFile("tour-share-b.ts");
    const diff = mkCross([a, b], emptyAi(), { mode: "branch", snapshotKey: "share:branch" });
    const tour = mkCross([b, a], emptyAi(), { mode: "tour", snapshotKey: "share:tour" });
    expect(headerOf(tour, a.path)).toBeDefined();
    expect(headerOf(tour, a.path)).toBe(headerOf(diff, a.path));
    expect(headerOf(tour, b.path)).toBe(headerOf(diff, b.path));
  });

  it("a file with findings is laid out by each view's own placement", () => {
    const a = makeSimpleFile("tour-finding-a.ts");
    const ai = emptyAi([], [finding("tf1", a.path, 1)]);
    const diff = mkCross([a], ai, { mode: "branch", snapshotKey: "place:branch" });
    const tour = mkCross([a], ai, { mode: "tour", snapshotKey: "place:tour" });
    expect(headerOf(tour, a.path)).not.toBe(headerOf(diff, a.path));
  });

  it("switching to another PR and back keeps the first PR's blocks", () => {
    const a = [makeSimpleFile("pr-switch-a1.ts"), makeSimpleFile("pr-switch-a2.ts")];
    const b = [makeSimpleFile("pr-switch-b.ts")];
    const first = mkCross(a, emptyAi(), { snapshotKey: "switch:a:1" });
    mkCross(b, emptyAi(), { snapshotKey: "switch:b:1" });
    const back = mkCross(a, emptyAi(), { snapshotKey: "switch:a:2" });
    expect(back).not.toBe(first);
    expect(headerOf(back, a[0].path)).toBeDefined();
    expect(headerOf(back, a[0].path)).toBe(headerOf(first, a[0].path));
  });

  it("drops the blocks of a file list four other lists ago", () => {
    const a = [makeSimpleFile("pr-old-a.ts")];
    const first = mkCross(a, emptyAi(), { snapshotKey: "old:a:1" });
    for (const n of [1, 2, 3, 4]) {
      mkCross([makeSimpleFile(`pr-old-${n}x.ts`), makeSimpleFile(`pr-old-${n}y.ts`)], emptyAi(), {
        snapshotKey: `old:${n}`,
      });
    }
    const back = mkCross(a, emptyAi(), { snapshotKey: "old:a:2" });
    expect(headerOf(back, a[0].path)).toBeDefined();
    expect(headerOf(back, a[0].path)).not.toBe(headerOf(first, a[0].path));
  });

  it("returning to a view reuses the model it left", () => {
    const a = makeSimpleFile("tour-return-a.ts");
    const b = makeSimpleFile("tour-return-b.ts");
    const diff = mkCross([a, b], emptyAi(), { mode: "branch", snapshotKey: "back:branch" });
    mkCross([b, a], emptyAi(), { mode: "tour", snapshotKey: "back:tour" });
    expect(mkCross([a, b], emptyAi(), { mode: "branch", snapshotKey: "back:branch" })).toBe(diff);
  });

  it("viewMode swap produces a different model object", () => {
    const f0 = file({
      path: "a.ts",
      hunks: [hunk({ lines: [line({ kind: "del", old_num: 1 }), line({ kind: "add", new_num: 1 })] })],
    });
    const ai = emptyAi();
    const u = mkCross([f0], ai, { viewMode: "unified", snapshotKey: "vm" });
    const s = mkCross([f0], ai, { viewMode: "split", snapshotKey: "vm" });
    expect(u).not.toBe(s);
  });

  it("adding a thread to ai.threads busts identity", () => {
    const f0 = makeSimpleFile("a.ts", 2);
    const a = mkCross([f0], emptyAi(), { snapshotKey: "av" });
    const t = thread("t-new", "a.ts", 1);
    const b = mkCross([f0], emptyAi([t]), { snapshotKey: "av" });
    expect(a).not.toBe(b);
    expect(a.identity).not.toBe(b.identity);
  });

  it("adding a thread to hunk.threads (not ai.threads) busts identity", () => {
    const f0 = makeSimpleFile("a.ts", 2);
    const a = mkCross([f0], emptyAi(), { snapshotKey: "hv" });
    const t = thread("hk-t", "a.ts", 1);
    const f0b = file({ path: "a.ts", hunks: [hunk({ lines: f0.hunks[0].lines, threads: [t] })] });
    const b = mkCross([f0b], emptyAi(), { snapshotKey: "hv" });
    expect(a.identity).not.toBe(b.identity);
  });

  it("editing a thread body or side busts cross-file identity", () => {
    const t = thread("t1", "a.ts", 1, {
      side: "RIGHT",
      root: { id: "t1-root", author: "me", kind: "you", timestamp: "", body_markdown: "short" },
    });
    const f0 = file({
      path: "a.ts",
      cache_key: "a",
      hunks: [hunk({ lines: [line({ kind: "context", old_num: 1, new_num: 1, text: "a" })], threads: [t] })],
    });
    const before = mkCross([f0], emptyAi([t]), { snapshotKey: "x-body" });
    const edited = thread("t1", "a.ts", 1, {
      side: "RIGHT",
      root: { id: "t1-root", author: "me", kind: "you", timestamp: "", body_markdown: "a much longer comment" },
    });
    f0.hunks[0].threads = [edited];
    const afterBody = mkCross([f0], emptyAi([edited]), { snapshotKey: "x-body" });
    expect(afterBody.identity).not.toBe(before.identity);
    const flipped = thread("t1", "a.ts", 1, {
      side: "LEFT",
      root: { id: "t1-root", author: "me", kind: "you", timestamp: "", body_markdown: "short" },
    });
    f0.hunks[0].threads = [flipped];
    const afterSide = mkCross([f0], emptyAi([flipped]), { snapshotKey: "x-body" });
    expect(afterSide.identity).not.toBe(before.identity);
  });

  it("toggling hideResolved changes identity", () => {
    const f0 = makeSimpleFile("a.ts", 1);
    const a = mkCross([f0], emptyAi(), { snapshotKey: "vis" });
    const b = mkCross([f0], emptyAi(), {
      snapshotKey: "vis",
      vis: { ...VIS_DEFAULT, hideResolved: true },
    });
    expect(a.identity).not.toBe(b.identity);
  });

  it("cache hit returns same object for identical inputs", () => {
    const f0 = makeSimpleFile("a.ts", 1);
    const a = mkCross([f0], emptyAi(), { snapshotKey: "hit" });
    const b = mkCross([f0], emptyAi(), { snapshotKey: "hit" });
    expect(a).toBe(b);
  });

  it("busts cross-file cache when file cache_key changes", () => {
    const f0 = makeSimpleFile("a.ts", 1);
    const a = mkCross([f0], emptyAi(), { snapshotKey: "same-tab" });
    f0.cache_key = "updated";
    f0.hunks = [
      hunk({
        lines: [
          line({ kind: "context", old_num: 1, new_num: 1 }),
          line({ kind: "add", new_num: 2, text: "new" }),
        ],
      }),
    ];
    const b = mkCross([f0], emptyAi(), { snapshotKey: "same-tab" });
    expect(a).not.toBe(b);
    expect(a.rows.length).toBe(3);
    expect(b.rows.length).toBe(4);
  });
});

describe("filesRenderFingerprint", () => {
  it("changes when line count changes", () => {
    const f = makeSimpleFile("a.ts", 1);
    const fp1 = filesRenderFingerprint([f]);
    f.hunks[0].lines.push(line({ kind: "add", new_num: 2, text: "x" }));
    const fp2 = filesRenderFingerprint([f]);
    expect(fp1).not.toBe(fp2);
    expect(diffLineCount(f)).toBe(2);
  });
});

describe("getCrossFileModel — thread/finding lookups", () => {
  it("threadRowIndex returns row index for an inline thread; null for unknown", () => {
    const t = thread("t1", "a.ts", 1);
    const f0 = file({
      path: "a.ts",
      hunks: [hunk({ lines: [line({ kind: "context", old_num: 1, new_num: 1 })], threads: [t] })],
    });
    const m = mkCross([f0], emptyAi([t]), { snapshotKey: "tr" });
    const idx = m.threadRowIndex("t1");
    expect(idx).toBe(3);
    expect(m.rows[idx].type).toBe("inline-thread");
    if (m.rows[idx].type === "inline-thread") {
      expect(m.rows[idx].threadId).toBe("t1");
    }
    expect(m.threadRowIndex("nope")).toBeNull();
  });

  it("findingRowIndex returns row index for a finding; null for unknown", () => {
    const fnd = finding("f1", "a.ts", 1);
    const f0 = file({
      path: "a.ts",
      hunks: [hunk({ lines: [line({ kind: "context", old_num: 1, new_num: 1 })] })],
    });
    const m = mkCross([f0], emptyAi([], [fnd]), { snapshotKey: "fr" });
    const idx = m.findingRowIndex("f1");
    expect(idx).toBe(3);
    expect(m.rows[idx].type).toBe("inline-finding");
    if (m.rows[idx].type === "inline-finding") {
      expect(m.rows[idx].findingId).toBe("f1");
    }
    expect(m.findingRowIndex("nope")).toBeNull();
  });
});

describe("applyCollapsedFiles", () => {
  it("keeps file headers and drops body rows for collapsed paths", () => {
    const f0 = makeSimpleFile("a.ts", 2);
    const f1 = makeSimpleFile("b.ts", 1);
    const model = mkCross([f0, f1], emptyAi(), { snapshotKey: "collapse" });
    const beforeRows = model.rows.length;
    expect(beforeRows).toBeGreaterThan(4);

    const collapsed = applyCollapsedFiles(model, new Set(["a.ts"]));
    expect(collapsed.rows.map((r) => r.type)).toEqual([
      "file-header",
      "file-header",
      "hunk-header",
      "content-unified",
    ]);
    const aHeader = collapsed.rows.filter((r) => r.filePath === "a.ts");
    expect(aHeader.every((r) => r.type === "file-header")).toBe(true);
    expect(aHeader).toHaveLength(1);

    const bRows = collapsed.rows.filter((r) => r.filePath === "b.ts");
    expect(bRows).toHaveLength(3);
    expect(collapsed.totalHeight).toBeLessThan(model.totalHeight);
    expect(collapsed.rows.length).toBeLessThan(beforeRows);
  });

  it("returns the same model reference when nothing is collapsed", () => {
    const f0 = makeSimpleFile("a.ts", 1);
    const model = mkCross([f0], emptyAi(), { snapshotKey: "no-collapse" });
    expect(applyCollapsedFiles(model, new Set())).toBe(model);
    expect(applyCollapsedFiles(model, new Set(["missing.ts"]))).toBe(model);
  });
});

describe("getCrossFileModel — LRU eviction", () => {
  it("evicts oldest entry past the size-4 limit", () => {
    const f0 = makeSimpleFile("a.ts", 1);
    const m1 = mkCross([f0], emptyAi(), { snapshotKey: "k1" });
    mkCross([f0], emptyAi(), { snapshotKey: "k2" });
    mkCross([f0], emptyAi(), { snapshotKey: "k3" });
    mkCross([f0], emptyAi(), { snapshotKey: "k4" });
    mkCross([f0], emptyAi(), { snapshotKey: "k5" });
    const m1Again = mkCross([f0], emptyAi(), { snapshotKey: "k1" });
    expect(m1Again).not.toBe(m1);
  });

  it("recently-accessed entry is not evicted", () => {
    const f0 = makeSimpleFile("a.ts", 1);
    const a1 = mkCross([f0], emptyAi(), { snapshotKey: "r-a" });
    mkCross([f0], emptyAi(), { snapshotKey: "r-b" });
    const a2 = mkCross([f0], emptyAi(), { snapshotKey: "r-a" });
    expect(a2).toBe(a1);
    mkCross([f0], emptyAi(), { snapshotKey: "r-c" });
    mkCross([f0], emptyAi(), { snapshotKey: "r-d" });
    mkCross([f0], emptyAi(), { snapshotKey: "r-e" });
    const a3 = mkCross([f0], emptyAi(), { snapshotKey: "r-a" });
    expect(a3).toBe(a1);
  });
});

describe("getFileBlock — word wrap heights", () => {
  it("multiplies unified content-row height by the wrapped line count", () => {
    const long = "x".repeat(100);
    const f = file({
      path: "wrap.ts",
      hunks: [
        hunk({
          lines: [
            line({ kind: "context", old_num: 1, new_num: 1, text: "short" }),
            line({ kind: "add", new_num: 2, text: long }),
          ],
        }),
      ],
    });
    const block = getFileBlock({ ...mkInputs(f, [f], emptyAi()), wrapCols: 80 });
    const content = block.rows.filter((r) => r.type === "content-unified");
    expect(content[0].height).toBe(LINE_HEIGHT);
    expect(content[1].height).toBe(2 * LINE_HEIGHT);
  });

  it("split rows take the taller of the two sides", () => {
    const long = "y".repeat(100);
    const f = file({
      path: "wrap-split.ts",
      hunks: [
        hunk({
          lines: [
            line({ kind: "del", old_num: 1, text: "short" }),
            line({ kind: "add", new_num: 1, text: long }),
          ],
        }),
      ],
    });
    const block = getFileBlock({ ...mkInputs(f, [f], emptyAi(), { viewMode: "split" }), wrapCols: 80 });
    const content = block.rows.filter((r) => r.type === "content-split");
    expect(content).toHaveLength(1);
    expect(content[0].height).toBe(2 * LINE_HEIGHT);
  });

  it("wrapCols is part of the block cache key", () => {
    const f = file({
      path: "wrap-key.ts",
      hunks: [hunk({ lines: [line({ kind: "context", old_num: 1, new_num: 1, text: "a" })] })],
    });
    const ai = emptyAi();
    const plain = getFileBlock(mkInputs(f, [f], ai));
    const wrapped = getFileBlock({ ...mkInputs(f, [f], ai), wrapCols: 80 });
    expect(plain).not.toBe(wrapped);
    expect(getFileBlock({ ...mkInputs(f, [f], ai), wrapCols: 80 })).toBe(wrapped);
  });
});

describe("getFileBlock / getCrossFileModel — max line columns", () => {
  it("tracks the widest line per side (marker prefix included)", () => {
    const f = file({
      path: "cols.ts",
      hunks: [
        hunk({
          lines: [
            line({ kind: "context", old_num: 1, new_num: 1, text: "ctx-8ch!" }),
            line({ kind: "del", old_num: 2, text: "d".repeat(30) }),
            line({ kind: "add", new_num: 2, text: "a".repeat(20) }),
          ],
        }),
      ],
    });
    const block = getFileBlock(mkInputs(f, [f], emptyAi()));
    expect(block.maxCols.all).toBe(32);
    expect(block.maxCols.left).toBe(32);
    expect(block.maxCols.right).toBe(22);

    const m = mkCross([f], emptyAi(), { snapshotKey: "maxcols" });
    expect(m.maxColsByFile.get("cols.ts")).toEqual(block.maxCols);
  });

  it("survives applyCollapsedFiles", () => {
    const f0 = makeSimpleFile("a.ts", 2);
    const f1 = makeSimpleFile("b.ts", 1);
    const model = mkCross([f0, f1], emptyAi(), { snapshotKey: "maxcols-collapse" });
    const collapsed = applyCollapsedFiles(model, new Set(["a.ts"]));
    expect(collapsed.maxColsByFile).toBe(model.maxColsByFile);
  });
});

describe("estimateThreadHeight", () => {
  it("grows when body columns shrink (split pane)", () => {
    const t = thread("t-wrap", "a.ts", 1, {
      root: {
        id: "t-wrap-root",
        author: "me",
        kind: "you",
        timestamp: "",
        body_markdown: "x".repeat(160),
      },
    });
    const wide = estimateThreadHeight(t, 80);
    const narrow = estimateThreadHeight(t, 40);
    expect(narrow).toBeGreaterThan(wide);
  });
});

describe("rowLineOnSide", () => {
  const f = file({
    path: "a.ts",
    hunks: [
      hunk({
        lines: [
          line({ kind: "context", old_num: 10, new_num: 10 }),
          line({ kind: "del", old_num: 11, new_num: null }),
          line({ kind: "add", old_num: null, new_num: 11 }),
          line({ kind: "add", old_num: null, new_num: 12 }),
          line({ kind: "context", old_num: 20, new_num: 30 }),
        ],
      }),
    ],
  });
  const unified = (lineIdx: number): CrossFileFlatRow => ({
    type: "content-unified",
    filePath: "a.ts",
    hunkIdx: 0,
    lineIdx,
    side: "unified",
    height: LINE_HEIGHT,
    identity: `cu:a.ts:0:${lineIdx}`,
  });
  const split = (splitRowIdx: number): CrossFileFlatRow => ({
    type: "content-split",
    filePath: "a.ts",
    hunkIdx: 0,
    splitRowIdx,
    side: "split",
    height: LINE_HEIGHT,
    identity: `cs:a.ts:0:${splitRowIdx}`,
  });
  const splitByHunk = [splitRows(f.hunks[0].lines)];

  it("reads a context line on the new side, by its new number", () => {
    expect(rowLineOnSide(unified(0), f, undefined, "new")).toBe(10);
    // Context lines are selected on the new side in unified view (that is the
    // side their `+` button passes), so the old side finds nothing.
    expect(rowLineOnSide(unified(0), f, undefined, "old")).toBeNull();
    // When the two numbers differ, the new one wins — matching the `+` button.
    expect(rowLineOnSide(unified(4), f, undefined, "new")).toBe(30);
  });

  it("keeps the two halves of a modify pair on their own sides", () => {
    expect(rowLineOnSide(unified(1), f, undefined, "old")).toBe(11);
    expect(rowLineOnSide(unified(1), f, undefined, "new")).toBeNull();
    expect(rowLineOnSide(unified(2), f, undefined, "new")).toBe(11);
    expect(rowLineOnSide(unified(2), f, undefined, "old")).toBeNull();
  });

  it("reads split rows from the requested pane", () => {
    expect(rowLineOnSide(split(0), f, splitByHunk, "old")).toBe(10);
    expect(rowLineOnSide(split(1), f, splitByHunk, "new")).toBe(11);
    expect(rowLineOnSide(split(1), f, splitByHunk, "old")).toBe(11);
  });

  it("returns null for rows that carry no line, and for an unknown side", () => {
    const header: CrossFileFlatRow = {
      type: "hunk-header",
      filePath: "a.ts",
      hunkIdx: 0,
      height: HUNK_HEADER_HEIGHT,
      identity: "hh:a.ts:0",
    };
    expect(rowLineOnSide(header, f, splitByHunk, "new")).toBeNull();
    expect(rowLineOnSide(unified(3), f, undefined, null)).toBeNull();
    expect(rowLineOnSide(split(1), f, splitByHunk, null)).toBeNull();
  });
});

describe("estimateFindingHeight", () => {
  it("grows when body columns shrink (split pane)", () => {
    const f: FlatFinding = {
      id: "f-wrap",
      file: "a.ts",
      line: 1,
      hunk_index: 0,
      severity: "med",
      expert_label: null,
      agent_label: "General",
      raised_by: [],
      providers: [],
      security_stage: false,
      pre_existing: false,
      mark: null,
      title: "t",
      message_markdown: "x".repeat(160),
      promoted_to: null,
      thread_id: null,
    };
    const wide = estimateFindingHeight(f, 80);
    const narrow = estimateFindingHeight(f, 40);
    expect(narrow).toBeGreaterThan(wide);
  });
});

describe("side-by-side document rows", () => {
  it("keeps raw unified rows for the document even in split view", () => {
    const doc = makeSimpleFile("side.md");
    const raw = makeSimpleFile("side.ts");
    const model = mkCross([doc, raw], emptyAi(), { viewMode: "split", sidePaths: new Set([doc.path]) });
    expect(model.rows.filter((r) => r.filePath === doc.path).map((r) => r.type))
      .toEqual(["file-header", "hunk-header", "content-unified", "content-unified"]);
    expect(model.rows.filter((r) => r.filePath === raw.path).map((r) => r.type))
      .toEqual(["file-header", "hunk-header", "content-split", "content-split"]);
    expect(rowLineOnSide(model.rows[3], doc, undefined, "new")).toBe(2);
  });

  it("rebuilds when a file enters side by side and wraps at the half width", () => {
    const doc = makeSimpleFile("wrap.md", 1);
    doc.hunks[0].lines[0].text = "x".repeat(50);
    const plain = mkCross([doc], emptyAi(), { snapshotKey: "side-wrap" });
    const side = mkCross([doc], emptyAi(), {
      snapshotKey: "side-wrap", sidePaths: new Set([doc.path]), sideWrapCols: 20,
    });
    expect(side.identity).not.toBe(plain.identity);
    expect(side.rows[2].height).toBeGreaterThan(plain.rows[2].height);
  });
});

describe("pillar-header rows", () => {
  const spec = (pillarId: string, index: number, anchorPath: string | null): PillarHeaderSpec => ({
    pillarId,
    index,
    total: 2,
    title: `Pillar ${pillarId}`,
    narrativeMarkdown: "Reads the schema first.",
    anchorPath,
  });

  it("sit above their anchor file and index into pillarStartRow", () => {
    const a = makeSimpleFile("a.ts", 1);
    const b = makeSimpleFile("b.ts", 1);
    const m = mkCross([a, b], emptyAi(), {
      snapshotKey: "pillars",
      pillarHeaders: [spec("p1", 1, "a.ts"), spec("p2", 2, "b.ts")],
    });
    expect(m.rows.map((r) => r.type)).toEqual([
      "pillar-header",
      "file-header",
      "hunk-header",
      "content-unified",
      "pillar-header",
      "file-header",
      "hunk-header",
      "content-unified",
    ]);
    expect(m.pillarStartRow.get("p1")).toBe(0);
    expect(m.pillarStartRow.get("p2")).toBe(4);
    expect(m.fileStartRow.get("b.ts")).toBe(5);
    expect(m.rows[0].filePath).toBe("");
    expect(m.cumulativeOffsets[1]).toBe(m.rows[0].height);
  });

  it("go last when their anchor is not drawn", () => {
    const a = makeSimpleFile("a.ts", 1);
    const m = mkCross([a], emptyAi(), {
      snapshotKey: "pillars-trailing",
      pillarHeaders: [spec("p1", 1, "a.ts"), spec("p2", 2, "gone.ts")],
    });
    expect(m.pillarStartRow.get("p2")).toBe(m.rows.length - 1);
  });

  it("change the model identity, and none outside the Tour leave it as before", () => {
    const a = makeSimpleFile("a.ts", 1);
    const plain = mkCross([a], emptyAi(), { snapshotKey: "pillars-id" });
    const toured = mkCross([a], emptyAi(), { snapshotKey: "pillars-id", pillarHeaders: [spec("p1", 1, "a.ts")] });
    expect(toured.identity).not.toBe(plain.identity);
    expect(plain.pillarStartRow.size).toBe(0);
  });

  it("survive collapsing the file above them", () => {
    const a = makeSimpleFile("a.ts", 1);
    const b = makeSimpleFile("b.ts", 1);
    const m = mkCross([a, b], emptyAi(), {
      snapshotKey: "pillars-collapse",
      pillarHeaders: [spec("p1", 1, "a.ts"), spec("p2", 2, "b.ts")],
    });
    const collapsed = applyCollapsedFiles(m, new Set(["a.ts"]));
    expect(collapsed.rows.map((r) => r.type)).toEqual([
      "pillar-header",
      "file-header",
      "pillar-header",
      "file-header",
      "hunk-header",
      "content-unified",
    ]);
    expect(collapsed.pillarStartRow.get("p2")).toBe(2);
  });

  it("estimate more height for a longer narrative", () => {
    expect(estimatePillarHeaderHeight("")).toBe(PILLAR_HEADER_BASE_HEIGHT);
    expect(estimatePillarHeaderHeight("x".repeat(400))).toBeGreaterThan(estimatePillarHeaderHeight("short"));
  });
});

describe("getFileBlock — one large deletion", () => {
  it("does not rescan the hunk for every deleted line", () => {
    const count = 3_000;
    let reads = 0;
    const lines = Array.from({ length: count }, (_, i) =>
      Object.defineProperty(line({ kind: "del", old_num: i + 1, text: "gone" }), "new_num", {
        enumerable: true,
        get: () => {
          reads += 1;
          return null;
        },
      }),
    );
    const f = file({ path: "large-deletion.lock", hunks: [hunk({ lines })] });
    const block = getFileBlock(mkInputs(f, [f], emptyAi()));
    expect(block.rows.length).toBe(count + 2);
    expect(reads).toBeLessThan(count * 20);
  });
});

describe("getFileBlock — a very long line", () => {
  it("estimates the height of the drawn prefix, not the whole line", () => {
    const f = file({ path: "dist/app.js", hunks: [hunk({ lines: [line({ kind: "add", new_num: 1, text: "x".repeat(300_000) })] })] });
    const block = getFileBlock({ ...mkInputs(f, [f], emptyAi()), wrapCols: 100 });
    expect(block.rows[2].height).toBeLessThan(60 * LINE_HEIGHT);
  });

  it("estimates the whole line once it is shown in full, only for the text that was expanded", () => {
    const text = "x".repeat(300_000);
    const f = file({ path: "dist/full.js", hunks: [hunk({ lines: [line({ kind: "add", new_num: 1, text })] })] });
    const heights = (viewMode: "unified" | "split", key: string, held: string, id: number) =>
      getFileBlock({
        ...mkInputs(f, [f], emptyAi(), { viewMode }),
        wrapCols: 100,
        expandedLines: new Map([[key, { path: f.path, text: held, id }]]),
      }).rows[2].height;
    expect(heights("unified", "cu:dist/full.js:0:0", text, 1)).toBeGreaterThan(3_000 * LINE_HEIGHT);
    expect(heights("split", "cs:dist/full.js:0:0:new", text, 2)).toBeGreaterThan(3_000 * LINE_HEIGHT);
    expect(heights("unified", "cu:dist/full.js:0:0", "y".repeat(300_000), 3)).toBeLessThan(60 * LINE_HEIGHT);
  });
});

describe("fileAnnotationFingerprint", () => {
  const a = file({ path: "src/a.ts", hunks: [] });
  const b = file({ path: "src/b.ts", hunks: [] });

  it("changes with a finding on its own file and ignores the other files'", () => {
    const base = buildAnnotationIndex(emptyAi([], [finding("fa", "src/a.ts", null)]), [a, b], "branch", VIS_DEFAULT);
    const moreOnB = buildAnnotationIndex(
      emptyAi([], [finding("fa", "src/a.ts", null), finding("fb", "src/b.ts", 3)]),
      [a, b],
      "branch",
      VIS_DEFAULT,
    );
    const moreOnA = buildAnnotationIndex(
      emptyAi([], [finding("fa", "src/a.ts", null), finding("fa2", "src/a.ts", 4)]),
      [a, b],
      "branch",
      VIS_DEFAULT,
    );
    expect(fileAnnotationFingerprint(a, moreOnB)).toBe(fileAnnotationFingerprint(a, base));
    expect(fileAnnotationFingerprint(a, moreOnA)).not.toBe(fileAnnotationFingerprint(a, base));
  });

  it("reads the review's findings once per index, not once per file", () => {
    const files = Array.from({ length: 50 }, (_, i) => file({ path: `src/f${i}.ts`, hunks: [] }));
    const index = buildAnnotationIndex(
      emptyAi([], files.map((f, i) => finding(`f${i}`, f.path, null))),
      files,
      "branch",
      VIS_DEFAULT,
    );
    let scans = 0;
    const values = index.findingMap.values.bind(index.findingMap);
    index.findingMap.values = () => {
      scans++;
      return values();
    };
    for (const f of files) fileAnnotationFingerprint(f, index);
    expect(scans).toBe(1);
  });
});

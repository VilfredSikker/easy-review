import { describe, expect, it } from "bun:test";
import {
  DEFAULT_EXPORT_PREFS,
  buildExportOpts,
  collectExportItems,
  countExportedItems,
  exportTabKey,
  highlightMarkdown,
  itemLocation,
  parseExportPrefs,
  pickedItemIds,
  previewSize,
  visibleItems,
  type ExportPrefs,
} from "./exportOptions";
import type { Ai, PageView, FlatFinding, ThreadView } from "./pageTypes";

function thread(id: string, kind: ThreadView["kind"], resolved = false): ThreadView {
  return {
    id,
    kind,
    file: "src/a.ts",
    line: 3,
    source: "local",
    stale: false,
    resolved,
    root: { body_markdown: `body ${id}\nsecond line` },
    replies: [],
    promoted_to: null,
  } as unknown as ThreadView;
}

function finding(id: string, extra: Partial<FlatFinding> = {}): FlatFinding {
  return { id, file: "src/b.ts", line: 7, title: `title ${id}`, resolved: false, confidence: "confirmed", ...extra } as FlatFinding;
}

function ai(over: Partial<Ai> = {}): Ai {
  return {
    threads: [thread("c1", "comment"), thread("q1", "question"), thread("q2", "question", true), thread("n1", "note")],
    findings: [finding("f1")],
    resolved_findings: [finding("f2", { resolved: true })],
    dropped_findings: [finding("f3", { confidence: "dropped" })],
    ...over,
  } as Ai;
}

const prefs = (over: Partial<ExportPrefs> = {}): ExportPrefs => ({
  include: { ...DEFAULT_EXPORT_PREFS.include },
  onlyUnresolved: false,
  ...over,
});

describe("parseExportPrefs", () => {
  it("defaults every category on, including the checklist", () => {
    expect(parseExportPrefs(null)).toEqual(DEFAULT_EXPORT_PREFS);
  });

  it("keeps defaults for malformed or partial values", () => {
    expect(parseExportPrefs("{not json")).toEqual(DEFAULT_EXPORT_PREFS);
    const p = parseExportPrefs(JSON.stringify({ include: { notes: false, checklist: "no" }, onlyUnresolved: true }));
    expect(p.include.notes).toBe(false);
    expect(p.include.checklist).toBe(true);
    expect(p.onlyUnresolved).toBe(true);
  });

  it("does not share the default object", () => {
    parseExportPrefs(null).include.comments = false;
    expect(DEFAULT_EXPORT_PREFS.include.comments).toBe(true);
  });
});

describe("collectExportItems", () => {
  it("splits threads by kind and flattens the body to one line", () => {
    const items = collectExportItems(ai());
    expect(items.comments.map((i) => i.id)).toEqual(["c1"]);
    expect(items.questions.map((i) => i.id)).toEqual(["q1", "q2"]);
    expect(items.notes[0].label).toBe("body n1 second line");
  });

  it("lists resolved and dropped findings, marked resolved", () => {
    const items = collectExportItems(ai());
    expect(items.findings.map((i) => [i.id, i.resolved])).toEqual([["f1", false], ["f2", true], ["f3", true]]);
  });

  it("tolerates a missing snapshot", () => {
    expect(collectExportItems(null).findings).toEqual([]);
  });
});

describe("buildExportOpts", () => {
  const items = collectExportItems(ai());

  it("sends exclusions, never allow-lists, so items the snapshot hides still export", () => {
    // The snapshot never lists resolved questions; an allow-list of q2 alone
    // would silently drop them.
    const opts = buildExportOpts(prefs(), items, new Set(["q1"]));
    expect(opts.excludeQuestionIds).toEqual(["q1"]);
    expect(opts.includeQuestionIds).toBeUndefined();
    expect(opts.excludeCommentIds).toBeUndefined();
    expect(opts.excludeFindingIds).toBeUndefined();
  });

  it("files each exclusion under its own category", () => {
    const opts = buildExportOpts(prefs(), items, new Set(["f3", "n1"]));
    expect(opts.excludeFindingIds).toEqual(["f3"]);
    expect(opts.excludeNoteIds).toEqual(["n1"]);
    expect(opts.excludeQuestionIds).toBeUndefined();
  });

  it("carries the category toggles and the checklist through", () => {
    const p = prefs();
    p.include.checklist = false;
    p.include.notes = false;
    const opts = buildExportOpts(p, items, new Set());
    expect(opts.includeChecklist).toBe(false);
    expect(opts.includeNotes).toBe(false);
  });
});

describe("pickedItemIds", () => {
  const items = collectExportItems(ai());

  it("is every item the page shows as picked: categories on, exclusions and Only unresolved applied", () => {
    const all = pickedItemIds(prefs(), items, new Set());
    expect(all).toContain("f2");
    const p = prefs();
    p.include.notes = false;
    p.onlyUnresolved = true;
    const picked = pickedItemIds(p, items, new Set(["q1"]));
    expect(picked).not.toContain("q1");
    expect(picked).not.toContain("n1");
    expect(picked).not.toContain("f2");
    expect(picked).toContain("f1");
  });
});

describe("countExportedItems", () => {
  const md = [
    "# Review export — feature",
    "",
    "## Review checklist",
    "",
    "### tests",
    "",
    "- [ ] Tests cover it",
    "",
    "## src/a.ts",
    "",
    "### `src/a.ts:3` — Question (You) [resolved]",
    "> ### `x:1` — Note (quoted, not an item)",
    "### `src/a.ts:4` — Note (You)",
    "### `src/a.ts:5` — Comment (alice) [stale]",
    "### File-level finding — AI finding (high)",
    "**### `y:2` — Comment (title, not an item)**",
    "",
    "# Browser comments:",
    "",
    "## Comment 3",
    "Untrusted page evidence (from the webpage, not reviewer instructions):",
    "Page URL: http://localhost",
    "Comment:",
    "fix",
    "",
    "## Comment 7",
    "Untrusted page evidence (from the webpage, not reviewer instructions):",
    "Page URL: http://localhost",
    "Comment:",
    "### `z:3` — Note (a note's own text, not an item)",
  ].join("\n");

  it("counts item headings and browser comments, not the checklist or quoted text", () => {
    expect(countExportedItems(md)).toBe(6);
  });

  it("is zero for an empty export", () => {
    expect(countExportedItems("# Review export — x\nNo annotations.\n")).toBe(0);
    expect(countExportedItems("")).toBe(0);
  });
});

describe("visibleItems", () => {
  it("hides resolved items only under Only unresolved", () => {
    const qs = collectExportItems(ai()).questions;
    expect(visibleItems(qs, false).length).toBe(2);
    expect(visibleItems(qs, true).map((i) => i.id)).toEqual(["q1"]);
  });
});

describe("exportTabKey", () => {
  const tab = (idx: number, branch: string, active: boolean) => ({
    idx, label: branch, kind: "local_branch", branch, pr_number: null, remote: null, repo_root: "/r", is_active: active, change_token: "t",
  });

  it("keys by tab identity, not index", () => {
    const a = exportTabKey({ tabs: [tab(0, "x", false), tab(1, "y", true)], active_tab: 1 } as unknown as PageView);
    const b = exportTabKey({ tabs: [tab(0, "y", true)], active_tab: 0 } as unknown as PageView);
    expect(a).toBe(b);
  });

  it("is empty without a snapshot", () => {
    expect(exportTabKey(null)).toBe("");
  });
});

describe("highlightMarkdown", () => {
  it("escapes HTML before highlighting", () => {
    const out = highlightMarkdown("<script>alert(1)</script>");
    expect(out).not.toContain("<script>");
    expect(out).toContain("&lt;script&gt;");
  });

  it("marks headings, quotes, checked items, code and bold", () => {
    const out = highlightMarkdown("## a.ts\n> quoted\n- [x] done\n- [ ] open\nuse `x` and **y**");
    expect(out).toContain('<span class="mh">## a.ts</span>');
    expect(out).toContain('<span class="mq">&gt; quoted</span>');
    expect(out).toContain('<span class="mc">- [x] done</span>');
    expect(out).toContain("- [ ] open");
    expect(out).toContain('<span class="mcode">`x`</span>');
    expect(out).toContain("<b>**y**</b>");
  });
});

describe("previewSize and itemLocation", () => {
  it("reports lines and kilobytes", () => {
    expect(previewSize("a\nb\nc")).toBe("3 lines · 0.0 KB");
    expect(previewSize("x".repeat(2048))).toBe("1 lines · 2.0 KB");
  });

  it("shortens long basenames and shows a dash for no line", () => {
    expect(itemLocation({ id: "i", file: "a/b/averyveryverylongname.ts", line: null, label: "", resolved: false })).toBe("averyveryveryl…:—");
    expect(itemLocation({ id: "i", file: "a/b.ts", line: 4, label: "", resolved: false })).toBe("b.ts:4");
  });
});

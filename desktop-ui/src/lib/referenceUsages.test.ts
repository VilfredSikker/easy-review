import { describe, expect, it } from "bun:test";
import {
  buildRulerMarks,
  clampPopoverPosition,
  collectMatches,
  collectUsageLines,
  groupUsagesByFile,
  USAGE_MATCH_CAP,
  usageContext,
  usageCountLabel,
  usageOverflowLabel,
  usagePreview,
  usagesPopoverKeyAction,
  type UsageLine,
  type UsageSource,
} from "./referenceUsages";
import { readFileSync } from "node:fs";
import { IDENTIFIER_MATCH_OPTIONS } from "./referenceHighlight";

const src = (rowIdx: number, filePath: string, lineNum: number | null, text: string): UsageSource => ({
  rowIdx,
  filePath,
  lineNum,
  text,
});

describe("collectUsageLines", () => {
  it("stops collecting at the cap, so a common identifier over a huge diff stays bounded", () => {
    const sources = Array.from({ length: USAGE_MATCH_CAP + 50 }, (_, i) => src(i, "a.ts", i + 1, "foo"));
    expect(collectUsageLines(sources, "foo")).toHaveLength(USAGE_MATCH_CAP);
    expect(collectUsageLines(sources, "foo", 10)).toHaveLength(10);
  });

  it("keeps only lines with whole-word matches, preserving order", () => {
    const sources = [
      src(0, "a.ts", 1, "const foo = 1;"),
      src(1, "a.ts", 2, "const foobar = foo;"),
      src(2, "b.ts", 5, "no match here"),
      src(3, "b.ts", 6, "foo(foo)"),
    ];
    const out = collectUsageLines(sources, "foo");
    expect(out.map((u) => u.rowIdx)).toEqual([0, 1, 3]);
    expect(out[0].ranges).toEqual([[6, 9]]);
    expect(out[1].ranges).toEqual([[15, 18]]);
    expect(out[2].ranges).toEqual([
      [0, 3],
      [4, 7],
    ]);
  });

  it("returns empty for an empty identifier or no matches", () => {
    expect(collectUsageLines([src(0, "a.ts", 1, "foo")], "")).toEqual([]);
    expect(collectUsageLines([src(0, "a.ts", 1, "bar")], "foo")).toEqual([]);
  });
});

describe("collectMatches", () => {
  const substring = { wordBoundary: false, caseSensitive: false };

  it("counts individual ranges across lines", () => {
    const sources = [
      src(0, "a.ts", 1, "foo(foo)"),
      src(1, "a.ts", 2, "no match"),
      src(2, "b.ts", 3, "foobar"),
    ];
    const out = collectMatches(sources, "foo", substring);
    expect(out.lines.map((l) => l.rowIdx)).toEqual([0, 2]);
    expect(out.total).toBe(3);
    expect(out.capped).toBe(false);
  });

  it("matches a full path query in substring mode", () => {
    const sources = [
      src(0, "api.ts", 1, 'route("/experiments/{experiment_id}/quality-control/wells")'),
      src(1, "api.ts", 2, "unrelated line"),
    ];
    const out = collectMatches(
      sources,
      "/experiments/{experiment_id}/quality-control/wells",
      substring,
    );
    expect(out.lines.map((l) => l.rowIdx)).toEqual([0]);
    expect(out.total).toBe(1);
  });

  it("stops at the cap, reports capped, and total equals the cap", () => {
    const sources = Array.from({ length: 10 }, (_, i) => src(i, "a.ts", i + 1, "x x x"));
    const out = collectMatches(sources, "x", substring, 7);
    expect(out.capped).toBe(true);
    expect(out.total).toBe(7);
    const ranges = out.lines.reduce((n, l) => n + l.ranges.length, 0);
    expect(ranges).toBe(7);
    expect(out.lines.length).toBe(3);
    expect(out.lines[2].ranges.length).toBe(1);
  });

  it("does not report capped when matches exactly exhaust the sources", () => {
    const sources = [src(0, "a.ts", 1, "x x")];
    const out = collectMatches(sources, "x", substring, 2);
    expect(out.total).toBe(2);
    expect(out.capped).toBe(false);
  });

  it("matches collectUsageLines in identifier mode without a cap", () => {
    const sources = [
      src(0, "a.ts", 1, "const foo = 1;"),
      src(1, "a.ts", 2, "const foobar = foo;"),
      src(3, "b.ts", 6, "foo(foo)"),
    ];
    const viaMatches = collectMatches(sources, "foo", IDENTIFIER_MATCH_OPTIONS, Infinity);
    expect(viaMatches.lines).toEqual(collectUsageLines(sources, "foo"));
    expect(viaMatches.total).toBe(4);
    expect(viaMatches.capped).toBe(false);
  });

  it("returns empty for an empty query", () => {
    expect(collectMatches([src(0, "a.ts", 1, "foo")], "", substring)).toEqual({
      lines: [],
      total: 0,
      capped: false,
    });
  });
});

describe("groupUsagesByFile", () => {
  const usage = (rowIdx: number, filePath: string): UsageLine => ({
    ...src(rowIdx, filePath, rowIdx, "foo"),
    ranges: [[0, 3]],
  });

  it("groups consecutive usages by file", () => {
    const grouped = groupUsagesByFile([usage(0, "a.ts"), usage(1, "a.ts"), usage(2, "b.ts")]);
    expect(grouped.groups.map((g) => g.filePath)).toEqual(["a.ts", "b.ts"]);
    expect(grouped.groups[0].usages.length).toBe(2);
    expect(grouped.groups[1].usages.length).toBe(1);
    expect(grouped.total).toBe(3);
    expect(grouped.shown).toBe(3);
  });

  it("caps usages across groups and reports total vs shown", () => {
    const usages = [usage(0, "a.ts"), usage(1, "a.ts"), usage(2, "b.ts"), usage(3, "c.ts")];
    const grouped = groupUsagesByFile(usages, 3);
    expect(grouped.shown).toBe(3);
    expect(grouped.total).toBe(4);
    expect(grouped.groups.map((g) => g.filePath)).toEqual(["a.ts", "b.ts"]);
  });

  it("handles empty input", () => {
    expect(groupUsagesByFile([])).toEqual({ groups: [], total: 0, matches: 0, shown: 0 });
  });
});

describe("usagePreview", () => {
  it("splits around the match and strips leading indentation", () => {
    expect(usagePreview("    const foo = 1;", [10, 13])).toEqual({
      prefix: "const ",
      match: "foo",
      suffix: " = 1;",
    });
  });

  it("left-truncates a long prefix so the match stays visible", () => {
    const text = "x".repeat(40) + "foo()";
    const p = usagePreview(text, [40, 43], 10);
    expect(p.prefix).toBe("…" + "x".repeat(9));
    expect(p.match).toBe("foo");
    expect(p.suffix).toBe("()");
  });

  it("truncates the suffix to fit the total budget", () => {
    const text = "foo" + "y".repeat(100);
    const p = usagePreview(text, [0, 3], 24, 20);
    expect(p.prefix).toBe("");
    expect(p.match).toBe("foo");
    expect(p.suffix.length).toBe(17);
    expect(p.suffix.endsWith("…")).toBe(true);
  });

  it("keeps long suffixes under the default budget (popover scrolls horizontally)", () => {
    const text = "foo" + "y".repeat(150);
    expect(usagePreview(text, [0, 3])).toEqual({
      prefix: "",
      match: "foo",
      suffix: "y".repeat(150),
    });
    const huge = usagePreview("foo" + "y".repeat(1000), [0, 3]);
    expect(huge.suffix.length).toBe(237);
    expect(huge.suffix.endsWith("…")).toBe(true);
  });

  it("leaves short lines untouched", () => {
    expect(usagePreview("a foo b", [2, 5])).toEqual({ prefix: "a ", match: "foo", suffix: " b" });
  });
});

describe("usageContext", () => {
  const hsrc = (
    rowIdx: number,
    filePath: string,
    lineNum: number,
    text: string,
    hunkIdx: number,
  ): UsageSource => ({ rowIdx, filePath, lineNum, text, hunkIdx });

  const sources: UsageSource[] = [
    hsrc(0, "a.ts", 1, "line one", 0),
    hsrc(1, "a.ts", 2, "line two", 0),
    hsrc(2, "a.ts", 3, "foo here", 0),
    hsrc(3, "a.ts", 4, "line four", 0),
    hsrc(4, "a.ts", 5, "line five", 0),
    hsrc(6, "a.ts", 20, "foo again", 1),
    hsrc(7, "a.ts", 21, "tail line", 1),
    hsrc(9, "b.ts", 1, "other file foo", 0),
  ];

  it("returns the match plus two lines above and below within the hunk", () => {
    const out = usageContext(sources, sources[2]);
    expect(out.map((l) => l.lineNum)).toEqual([1, 2, 3, 4, 5]);
    expect(out.map((l) => l.isMatch)).toEqual([false, false, true, false, false]);
    expect(out[2].text).toBe("foo here");
  });

  it("does not cross hunk boundaries", () => {
    const out = usageContext(sources, sources[5]);
    expect(out.map((l) => l.lineNum)).toEqual([20, 21]);
    expect(out.map((l) => l.isMatch)).toEqual([true, false]);
  });

  it("does not cross file boundaries", () => {
    const out = usageContext(sources, sources[7]);
    expect(out).toEqual([
      { rowIdx: 9, lineNum: 1, text: "other file foo", isMatch: true },
    ]);
  });

  it("truncates context at the first line of the list", () => {
    const out = usageContext(sources, sources[0]);
    expect(out.map((l) => l.lineNum)).toEqual([1, 2, 3]);
    expect(out[0].isMatch).toBe(true);
  });

  it("truncates context at the last line of the list", () => {
    const trimmed = sources.slice(0, 7);
    const out = usageContext(trimmed, trimmed[6]);
    expect(out.map((l) => l.lineNum)).toEqual([20, 21]);
    expect(out[1].isMatch).toBe(true);
  });

  it("honors a custom contextLines count", () => {
    const out = usageContext(sources, sources[2], 1);
    expect(out.map((l) => l.lineNum)).toEqual([2, 3, 4]);
  });

  it("treats undefined hunkIdx as a single run per file", () => {
    const flat = [
      src(0, "a.ts", 1, "one"),
      src(1, "a.ts", 2, "two"),
      src(2, "a.ts", 3, "three"),
    ];
    const out = usageContext(flat, flat[1], 2);
    expect(out.map((l) => l.lineNum)).toEqual([1, 2, 3]);
  });

  it("disambiguates collapsed-file usages (shared rowIdx -1) by filePath", () => {
    const collapsed: UsageSource[] = [
      { rowIdx: -1, filePath: "a.ts", lineNum: 1, text: "before a", hunkIdx: 0, lineIdx: 0 },
      { rowIdx: -1, filePath: "a.ts", lineNum: 2, text: "foo in a", hunkIdx: 0, lineIdx: 1 },
      { rowIdx: -1, filePath: "b.ts", lineNum: 1, text: "before b", hunkIdx: 0, lineIdx: 0 },
      { rowIdx: -1, filePath: "b.ts", lineNum: 2, text: "foo in b", hunkIdx: 0, lineIdx: 1 },
    ];
    const out = usageContext(collapsed, collapsed[3], 1);
    expect(out.map((l) => l.text)).toEqual(["before b", "foo in b"]);
    expect(out.map((l) => l.isMatch)).toEqual([false, true]);
  });

  it("uses the (hunkIdx, lineIdx) anchor to pick the right hunk in a collapsed file", () => {
    const dup: UsageSource[] = [
      { rowIdx: -1, filePath: "a.ts", lineNum: 3, text: "ctx", hunkIdx: 0, lineIdx: 0 },
      { rowIdx: -1, filePath: "a.ts", lineNum: 4, text: "foo()", hunkIdx: 0, lineIdx: 1 },
      { rowIdx: -1, filePath: "a.ts", lineNum: 4, text: "foo()", hunkIdx: 1, lineIdx: 0 },
      { rowIdx: -1, filePath: "a.ts", lineNum: 5, text: "after", hunkIdx: 1, lineIdx: 1 },
    ];
    const out = usageContext(dup, dup[2], 1);
    expect(out.map((l) => l.text)).toEqual(["foo()", "after"]);
    expect(out.map((l) => l.isMatch)).toEqual([true, false]);
  });

  it("falls back to the usage line alone when it is not in the sources", () => {
    const out = usageContext(sources, { rowIdx: 99, filePath: "z.ts", lineNum: 7, text: "gone" });
    expect(out).toEqual([{ rowIdx: 99, lineNum: 7, text: "gone", isMatch: true }]);
  });

  it("distinguishes split-row sides sharing a rowIdx by text and lineNum", () => {
    const split = [
      hsrc(0, "a.ts", 9, "old side foo", 0),
      { rowIdx: 0, filePath: "a.ts", lineNum: 10, text: "new side foo", hunkIdx: 0 },
      hsrc(1, "a.ts", 11, "after", 0),
    ];
    const out = usageContext(split, split[1], 1);
    expect(out.map((l) => l.text)).toEqual(["old side foo", "new side foo", "after"]);
    expect(out.map((l) => l.isMatch)).toEqual([false, true, false]);
  });
});

describe("buildRulerMarks", () => {
  it("maps content offsets to ruler pixels proportionally", () => {
    const marks = buildRulerMarks(
      [
        { rowIdx: 0, offsetPx: 0 },
        { rowIdx: 10, offsetPx: 5000 },
      ],
      10000,
      500,
    );
    expect(marks).toEqual([
      { rowIdx: 0, topPx: 0, count: 1 },
      { rowIdx: 10, topPx: 250, count: 1 },
    ]);
  });

  it("clamps the last mark inside the ruler", () => {
    const marks = buildRulerMarks([{ rowIdx: 9, offsetPx: 10000 }], 10000, 500, 3);
    expect(marks).toEqual([{ rowIdx: 9, topPx: 497, count: 1 }]);
  });

  it("merges marks that would overlap and accumulates the cluster count", () => {
    const marks = buildRulerMarks(
      [
        { rowIdx: 0, offsetPx: 0 },
        { rowIdx: 1, offsetPx: 24 },
        { rowIdx: 2, offsetPx: 5000 },
      ],
      10000,
      500,
      3,
    );
    expect(marks.map((m) => m.rowIdx)).toEqual([0, 2]);
    expect(marks.map((m) => m.count)).toEqual([2, 1]);
  });

  it("counts every row merged into a dense cluster", () => {
    const rows = Array.from({ length: 5 }, (_, i) => ({ rowIdx: i, offsetPx: i * 10 }));
    const marks = buildRulerMarks(rows, 10000, 500, 3);
    expect(marks).toEqual([{ rowIdx: 0, topPx: 0, count: 5 }]);
  });

  it("returns empty for degenerate geometry", () => {
    expect(buildRulerMarks([{ rowIdx: 0, offsetPx: 0 }], 0, 500)).toEqual([]);
    expect(buildRulerMarks([{ rowIdx: 0, offsetPx: 0 }], 1000, 0)).toEqual([]);
  });
});

describe("clampPopoverPosition", () => {
  const POPOVER_W = 600;
  const POPOVER_H = 320;

  it("returns the anchor when the box fits", () => {
    expect(clampPopoverPosition({ x: 100, y: 200 }, { w: POPOVER_W, h: POPOVER_H }, { w: 1280, h: 800 })).toEqual({
      left: 100,
      top: 200,
    });
  });

  it("clamps against the right and bottom viewport edges", () => {
    expect(clampPopoverPosition({ x: 1200, y: 750 }, { w: POPOVER_W, h: POPOVER_H }, { w: 1280, h: 800 })).toEqual({
      left: 1280 - POPOVER_W - 8,
      top: 800 - POPOVER_H - 8,
    });
  });

  it("clamps the 600px-wide popover on a mid-size viewport", () => {
    expect(clampPopoverPosition({ x: 900, y: 100 }, { w: POPOVER_W, h: POPOVER_H }, { w: 1024, h: 768 })).toEqual({
      left: 1024 - POPOVER_W - 8,
      top: 100,
    });
  });

  it("never goes above the padding minimum", () => {
    expect(clampPopoverPosition({ x: -50, y: -50 }, { w: POPOVER_W, h: POPOVER_H }, { w: 1280, h: 800 })).toEqual({
      left: 8,
      top: 8,
    });
  });

  it("pins to the left edge when the viewport is narrower than the popover", () => {
    expect(clampPopoverPosition({ x: 200, y: 100 }, { w: POPOVER_W, h: POPOVER_H }, { w: 500, h: 800 })).toEqual({
      left: 8,
      top: 100,
    });
  });

  it("prefers the top-left edge when the box cannot fit", () => {
    expect(clampPopoverPosition({ x: 100, y: 100 }, { w: 2000, h: 2000 }, { w: 1280, h: 800 })).toEqual({ left: 8, top: 8 });
  });
});

describe("usagesPopoverKeyAction", () => {
  const onScreen = { inField: false, diffOnScreen: true };

  it("navigates and jumps while the diff is on screen", () => {
    expect(usagesPopoverKeyAction("ArrowDown", onScreen)).toBe("next");
    expect(usagesPopoverKeyAction("ArrowUp", onScreen)).toBe("prev");
    expect(usagesPopoverKeyAction("Enter", onScreen)).toBe("jump");
    expect(usagesPopoverKeyAction("a", onScreen)).toBeNull();
  });

  it("leaves Enter and the arrows to the Overview once the diff is hidden", () => {
    const hidden = { inField: false, diffOnScreen: false };
    expect(usagesPopoverKeyAction("Enter", hidden)).toBeNull();
    expect(usagesPopoverKeyAction("ArrowDown", hidden)).toBeNull();
    expect(usagesPopoverKeyAction("ArrowUp", hidden)).toBeNull();
  });

  it("leaves keys typed into a field to that field", () => {
    expect(usagesPopoverKeyAction("Enter", { inField: true, diffOnScreen: true })).toBeNull();
  });
});

describe("usage count labels", () => {
  it("marks a capped list as a lower bound", () => {
    expect(usageCountLabel(1, false)).toBe("1 usage");
    expect(usageCountLabel(1, true)).toBe("1+ usages");
    expect(usageCountLabel(120, false)).toBe("120 usages");
    expect(usageOverflowLabel(20, false)).toBe("+20 more");
    expect(usageOverflowLabel(20, true)).toBe("20+ more");
  });

  it("counts the matches, so a capped list reads as the cap collectMatches stopped at", () => {
    const sources = Array.from({ length: 3 }, (_, i) => src(i, "src/ledger.ts", i + 1, "x x x"));
    const out = collectMatches(sources, "x", { wordBoundary: false, caseSensitive: false }, 4);
    const grouped = groupUsagesByFile(out.lines);
    expect(out.capped).toBe(true);
    expect(grouped.total).toBe(2);
    expect(grouped.matches).toBe(4);
    expect(usageCountLabel(grouped.matches, out.capped)).toBe("4+ usages");
  });

  it("is what the popover draws, with the capped flag", () => {
    const popover = readFileSync(new URL("./components/ReferenceUsagesPopover.svelte", import.meta.url), "utf8");
    expect(popover).toContain("usageCountLabel(grouped.matches, capped)");
    expect(popover).toContain("usageOverflowLabel(overflow, capped)");
  });
});

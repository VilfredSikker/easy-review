import { describe, expect, it } from "bun:test";
import { computeUnifiedPairs, splitRowsFor, unifiedPairsFor } from "./hunkPairing";
import { splitRows } from "./splitRows";
import type { HunkView, Line } from "./pageTypes";

function ln(kind: Line["kind"], text: string): Line {
  return { kind, text, old_num: kind === "add" ? null : 1, new_num: kind === "del" ? null : 1 };
}

function hunk(lines: Line[]): HunkView {
  return { header: "@@", old_start: 1, old_count: 1, new_start: 1, new_count: 1, lines, threads: [] };
}

const LINES = [ln("context", "a"), ln("del", "b"), ln("del", "c"), ln("add", "B"), ln("context", "d")];

describe("per-hunk pairing memo", () => {
  it("returns the same unified pairs for the same hunk object", () => {
    const h = hunk(LINES);
    const first = unifiedPairsFor(h);
    expect(unifiedPairsFor(h)).toBe(first);
    expect(first).toEqual(computeUnifiedPairs(h));
  });

  it("returns the same split rows for the same hunk object", () => {
    const h = hunk(LINES);
    const first = splitRowsFor(h);
    expect(splitRowsFor(h)).toBe(first);
    expect(first).toEqual(splitRows(h.lines));
  });

  it("recomputes for a replaced hunk, as a highlight apply produces", () => {
    const h = hunk(LINES);
    const before = splitRowsFor(h);
    const highlighted: HunkView = { ...h, lines: h.lines.map((l) => ({ ...l, spans: [] })) };
    const after = splitRowsFor(highlighted);
    expect(after).not.toBe(before);
    expect(after[0].left).toBe(highlighted.lines[0]);
    expect(unifiedPairsFor(highlighted)[1].partner).toBe(highlighted.lines[3]);
  });
});

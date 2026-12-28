import { describe, expect, it } from "bun:test";
import { SpanOverlay } from "./spanOverlay";
import type { FileView, HunkView } from "./pageTypes";

function hunks(text: string): HunkView[] {
  return [
    {
      header: "@@",
      lines: [{ kind: "add", text, old_num: null, new_num: null }],
    },
  ];
}

function file(path: string, h: HunkView[]): FileView {
  return { path, hunks: h, additions: 0, deletions: 0 } as unknown as FileView;
}

describe("SpanOverlay", () => {
  it("returns the file itself when nothing is recorded", () => {
    const f = file("a.ts", hunks("x"));
    expect(new SpanOverlay().displayed(f)).toBe(f);
  });

  it("shows the highlighted hunks for the same file object, memoised", () => {
    const o = new SpanOverlay();
    const f = file("a.ts", hunks("x"));
    const hl = hunks("x");
    o.set(f, hl);
    const shown = o.displayed(f);
    expect(shown).not.toBe(f);
    expect(shown.hunks).toBe(hl);
    expect(o.displayed(f)).toBe(shown);
    expect(f.hunks).not.toBe(hl);
  });

  it("keeps the highlight when the file is rebuilt around the same hunks", () => {
    const o = new SpanOverlay();
    const f = file("a.ts", hunks("x"));
    const hl = hunks("x");
    o.set(f, hl);
    const rebuilt = { ...f, additions: 3 };
    const shown = o.displayed(rebuilt);
    expect(shown.hunks).toBe(hl);
    expect(shown.additions).toBe(3);
    expect(o.displayed(rebuilt)).toBe(shown);
  });

  it("drops the entry when the hunks were replaced", () => {
    const o = new SpanOverlay();
    const f = file("a.ts", hunks("x"));
    o.set(f, hunks("x"));
    const replaced = file("a.ts", hunks("y"));
    expect(o.displayed(replaced)).toBe(replaced);
    expect(o.size).toBe(0);
  });

  it("clear empties it", () => {
    const o = new SpanOverlay();
    o.set(file("a.ts", hunks("x")), hunks("x"));
    o.clear();
    expect(o.size).toBe(0);
  });

  it("prune keeps only live paths", () => {
    const o = new SpanOverlay();
    o.set(file("a.ts", hunks("x")), hunks("x"));
    o.set(file("b.ts", hunks("x")), hunks("x"));
    o.prune(new Set(["b.ts"]));
    expect(o.size).toBe(1);
    const b = file("b.ts", hunks("x"));
    o.set(b, hunks("z"));
    o.prune(new Set(["b.ts"]));
    expect(o.size).toBe(1);
  });
});

import { describe, expect, it } from "bun:test";
import type { RulerGroup, RulerItem } from "../rulerGeometry";
import { rulerBands } from "./rulerBands";

function item(i: number, over: Partial<RulerItem> = {}): RulerItem {
  return { path: `src/f${i}.ts`, current: false, reviewed: false, annotations: 0, ...over } as RulerItem;
}

const group = (items: RulerItem[]): RulerGroup => ({ title: null, items });
const files = (n: number) => Array.from({ length: n }, (_, i) => item(i));
const count = (groups: RulerGroup[], px: number) => rulerBands(groups, px).flat().length;

describe("rulerBands", () => {
  it("draws one tick per file while they fit, or before the strip is measured", () => {
    expect(count([group(files(100))], 640)).toBe(100);
    expect(count([group(files(1000))], 0)).toBe(1000);
  });

  it("merges neighbouring files so a large diff stays inside the strip", () => {
    expect(count([group(files(2000))], 640) * 2).toBeLessThanOrEqual(640);
    const two = [group(files(400)), group(files(400))];
    expect(count(two, 640) * 2 + 6).toBeLessThanOrEqual(640);
  });

  it("keeps the current and annotated files visible in a merged tick", () => {
    const items = files(10).map((file) => ({ ...file, reviewed: true }));
    items[1] = item(1, { annotations: 1 });
    items[7] = item(7, { current: true });
    const [bands] = rulerBands([group(items)], 4);
    expect(bands.map((b) => b.state)).toEqual(["has", "cur"]);
  });
});

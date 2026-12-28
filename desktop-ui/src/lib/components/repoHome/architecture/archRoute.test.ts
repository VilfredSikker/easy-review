import { describe, expect, it } from "bun:test";
import { crossings, lineKind, routeLines, spreadEnds, uniteBounds, type Placed } from "./archRoute";

const box = (id: string, x: number, y: number, band: number): Placed => ({ id, x, y, w: 100, h: 40, band });

describe("lineKind", () => {
  it("reads down, up and sideways from the bands, not the rows", () => {
    expect(lineKind(box("a", 0, 0, 0), box("b", 0, 100, 1))).toBe("down");
    expect(lineKind(box("a", 0, 100, 1), box("b", 0, 0, 0))).toBe("up");
    expect(lineKind(box("a", 0, 0, 1), box("b", 0, 60, 1))).toBe("side");
  });
});

describe("spreadEnds", () => {
  it("leaves from the bottom going down, the top going up, and the top going sideways", () => {
    const tiles = new Map([box("a", 0, 0, 0), box("b", 200, 0, 0), box("c", 0, 100, 1)].map((held) => [held.id, held]));
    const ends = spreadEnds(tiles, [
      { from: "a", to: "c" },
      { from: "c", to: "b" },
      { from: "a", to: "b" },
    ]);
    expect(ends.get("a\u0000c\u0000from")?.y).toBe(40);
    expect(ends.get("a\u0000c\u0000to")?.y).toBe(100);
    expect(ends.get("c\u0000b\u0000from")?.y).toBe(100);
    expect(ends.get("c\u0000b\u0000to")?.y).toBe(40);
    expect(ends.get("a\u0000b\u0000from")?.y).toBe(0);
    expect(ends.get("a\u0000b\u0000to")?.y).toBe(0);
  });

  it("keeps a lone end in the middle of its side and spreads many inside the tile", () => {
    const tiles = new Map([box("hub", 100, 100, 1), box("l", 0, 0, 0), box("m", 100, 0, 0), box("r", 200, 0, 0)].map((held) => [held.id, held]));
    const lone = spreadEnds(tiles, [{ from: "m", to: "hub" }]);
    expect(lone.get("m\u0000hub\u0000to")?.x).toBe(150);
    const many = spreadEnds(tiles, ["r", "l", "m"].map((from) => ({ from, to: "hub" })));
    const xs = ["l", "m", "r"].map((from) => many.get(`${from}\u0000hub\u0000to`)?.x ?? 0);
    expect(xs).toEqual([...xs].sort((a, b) => a - b));
    expect(xs[0]).toBeGreaterThan(100);
    expect(xs[2]).toBeLessThan(200);
  });
});

describe("routeLines", () => {
  it("bows a long call around a tile in its way", () => {
    const tiles = new Map([box("top", 100, 0, 0), box("mid", 100, 100, 1), box("low", 100, 200, 2)].map((held) => [held.id, held]));
    const { lines, extent } = routeLines(tiles, [{ from: "top", to: "low" }]);
    expect(lines).toHaveLength(1);
    const n = (lines[0].path.match(/-?[\d.]+/g) ?? []).map(Number);
    const curve = { start: { x: n[0], y: n[1] }, c1: { x: n[2], y: n[3] }, c2: { x: n[4], y: n[5] }, end: { x: n[6], y: n[7] } };
    expect(crossings(curve, [tiles.get("mid")!])).toBeLessThan(10);
    expect(curve.c1.x).not.toBe(curve.start.x);
    expect(extent).not.toBeNull();
  });

  it("lifts a sideways call above its row, and skips calls to unknown tiles", () => {
    const tiles = new Map([box("a", 0, 100, 0), box("b", 300, 100, 0)].map((held) => [held.id, held]));
    const { lines, extent } = routeLines(tiles, [
      { from: "a", to: "b" },
      { from: "a", to: "ghost" },
    ]);
    expect(lines.map((held) => held.kind)).toEqual(["side"]);
    expect(extent!.y).toBeLessThan(100);
  });

  it("unites bounds", () => {
    expect(uniteBounds(null, { x: 1, y: 2, width: 3, height: 4 })).toEqual({ x: 1, y: 2, width: 3, height: 4 });
    expect(uniteBounds({ x: 0, y: 0, width: 10, height: 10 }, { x: -5, y: 5, width: 10, height: 10 })).toEqual({ x: -5, y: 0, width: 15, height: 15 });
  });
});

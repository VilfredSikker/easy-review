export interface Placed {
  id: string;
  x: number;
  y: number;
  w: number;
  h: number;
  band: number;
}

export interface Point {
  x: number;
  y: number;
}

export interface Bounds {
  x: number;
  y: number;
  width: number;
  height: number;
}

export type LineKind = "down" | "up" | "side";

export interface RoutedLine {
  key: string;
  from: string;
  to: string;
  kind: LineKind;
  path: string;
  start: Point;
  end: Point;
  mid: Point;
}

interface Curve {
  start: Point;
  c1: Point;
  c2: Point;
  end: Point;
}

type Side = "top" | "bottom";

interface Slot {
  key: string;
  end: "from" | "to";
  other: Placed;
}

const BOWS = [0, -0.55, 0.55, -1, 1];
const SAMPLES = 20;
const HIT_MARGIN = 4;
const SPREAD_START = 0.2;
const SPREAD_SPAN = 0.6;

export const lineKey = (from: string, to: string) => `${from}\u0000${to}`;

export function lineKind(from: Placed, to: Placed): LineKind {
  if (from.band < to.band) return "down";
  return from.band > to.band ? "up" : "side";
}

function sides(from: Placed, to: Placed): [Side, Side] {
  if (from.y < to.y) return ["bottom", "top"];
  if (from.y > to.y) return ["top", "bottom"];
  return ["top", "top"];
}

const centreX = (tile: Placed) => tile.x + tile.w / 2;

function byId(a: string, b: string): number {
  if (a === b) return 0;
  return a < b ? -1 : 1;
}

export function spreadEnds(tiles: ReadonlyMap<string, Placed>, edges: readonly { from: string; to: string }[]): Map<string, Point> {
  const slots = new Map<string, Slot[]>();
  const add = (tile: Placed, side: Side, slot: Slot) => {
    const key = `${tile.id}\u0000${side}`;
    const held = slots.get(key);
    if (held) held.push(slot);
    else slots.set(key, [slot]);
  };
  for (const edge of edges) {
    const from = tiles.get(edge.from);
    const to = tiles.get(edge.to);
    if (!from || !to || from === to) continue;
    const key = lineKey(edge.from, edge.to);
    const [fromSide, toSide] = sides(from, to);
    add(from, fromSide, { key, end: "from", other: to });
    add(to, toSide, { key, end: "to", other: from });
  }
  const at = new Map<string, Point>();
  for (const [slotKey, list] of slots) {
    const [id, side] = slotKey.split("\u0000");
    const tile = tiles.get(id);
    if (!tile) continue;
    list.sort((a, b) => centreX(a.other) - centreX(b.other) || byId(a.other.id, b.other.id));
    list.forEach((slot, index) => {
      const x = tile.x + tile.w * (SPREAD_START + SPREAD_SPAN * ((index + 0.5) / list.length));
      at.set(`${slot.key}\u0000${slot.end}`, { x, y: side === "bottom" ? tile.y + tile.h : tile.y });
    });
  }
  return at;
}

export function pointAt(curve: Curve, t: number): Point {
  const u = 1 - t;
  const a = u * u * u;
  const b = 3 * u * u * t;
  const c = 3 * u * t * t;
  const d = t * t * t;
  return {
    x: a * curve.start.x + b * curve.c1.x + c * curve.c2.x + d * curve.end.x,
    y: a * curve.start.y + b * curve.c1.y + c * curve.c2.y + d * curve.end.y,
  };
}

function inside(point: Point, tile: Placed, margin: number): boolean {
  return point.x > tile.x - margin && point.x < tile.x + tile.w + margin && point.y > tile.y - margin && point.y < tile.y + tile.h + margin;
}

export function crossings(curve: Curve, obstacles: readonly Placed[]): number {
  let hits = 0;
  for (let step = 1; step < SAMPLES; step++) {
    const point = pointAt(curve, step / SAMPLES);
    if (obstacles.some((tile) => inside(point, tile, HIT_MARGIN))) hits++;
  }
  return hits;
}

function levelCurve(start: Point, end: Point): Curve {
  const lift = Math.min(46, 22 + Math.abs(end.x - start.x) / 10);
  return { start, c1: { x: start.x, y: start.y - lift }, c2: { x: end.x, y: end.y - lift }, end };
}

function crossCurve(start: Point, end: Point, rises: boolean, bowWidth: number, obstacles: readonly Placed[]): Curve {
  const dy = end.y - start.y;
  const pull = Math.max(26, Math.abs(dy) * (rises ? 0.35 : 0.45)) * Math.sign(dy);
  const tries = BOWS.map((bow) => {
    const curve: Curve = {
      start,
      c1: { x: start.x + bow * bowWidth, y: start.y + pull },
      c2: { x: end.x + bow * bowWidth, y: end.y - pull },
      end,
    };
    return { curve, hits: crossings(curve, obstacles) };
  });
  return tries.reduce((best, held) => (held.hits < best.hits - 1 ? held : best), tries[0]).curve;
}

const num = (value: number) => String(Math.round(value * 10) / 10);

export function curvePath(curve: Curve): string {
  const { start, c1, c2, end } = curve;
  return `M ${num(start.x)} ${num(start.y)} C ${num(c1.x)} ${num(c1.y)} ${num(c2.x)} ${num(c2.y)} ${num(end.x)} ${num(end.y)}`;
}

function curveBounds(curve: Curve): Bounds {
  const points = Array.from({ length: SAMPLES + 1 }, (_, step) => pointAt(curve, step / SAMPLES));
  const xs = points.map((point) => point.x);
  const ys = points.map((point) => point.y);
  const x = Math.min(...xs);
  const y = Math.min(...ys);
  return { x, y, width: Math.max(...xs) - x, height: Math.max(...ys) - y };
}

export function uniteBounds(a: Bounds | null, b: Bounds): Bounds {
  if (!a) return b;
  const x = Math.min(a.x, b.x);
  const y = Math.min(a.y, b.y);
  return { x, y, width: Math.max(a.x + a.width, b.x + b.width) - x, height: Math.max(a.y + a.height, b.y + b.height) - y };
}

export function routeLines(
  tiles: ReadonlyMap<string, Placed>,
  edges: readonly { from: string; to: string }[],
): { lines: RoutedLine[]; extent: Bounds | null } {
  const ends = spreadEnds(tiles, edges);
  const all = [...tiles.values()];
  const lines: RoutedLine[] = [];
  let extent: Bounds | null = null;
  for (const edge of edges) {
    const from = tiles.get(edge.from);
    const to = tiles.get(edge.to);
    if (!from || !to || from === to) continue;
    const key = lineKey(edge.from, edge.to);
    const start = ends.get(`${key}\u0000from`);
    const end = ends.get(`${key}\u0000to`);
    if (!start || !end) continue;
    const obstacles = all.filter((tile) => tile !== from && tile !== to);
    const curve = from.y === to.y ? levelCurve(start, end) : crossCurve(start, end, from.y > to.y, from.w, obstacles);
    extent = uniteBounds(extent, curveBounds(curve));
    const kind = lineKind(from, to);
    lines.push({ key, from: edge.from, to: edge.to, kind, path: curvePath(curve), start, end, mid: pointAt(curve, kind === "up" ? 0.3 : 0.5) });
  }
  return { lines, extent };
}

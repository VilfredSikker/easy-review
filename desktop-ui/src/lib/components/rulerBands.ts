import { tickState, type RulerGroup, type RulerItem, type TickState } from "../rulerGeometry";

export interface RulerBand {
  path: string;
  state: TickState;
}

const TICK_HEIGHT = 2;
const GROUP_GAP = 6;

function bandState(items: readonly RulerItem[]): TickState {
  const states = items.map(tickState);
  if (states.includes("cur")) return "cur";
  if (states.includes("has")) return "has";
  return states.every((state) => state === "rev") ? "rev" : "plain";
}

function filesPerTick(groups: readonly RulerGroup[], availablePx: number): number {
  if (availablePx <= 0) return 1;
  const room = availablePx - Math.max(0, groups.length - 1) * GROUP_GAP;
  const fits = Math.max(1, Math.floor(room / TICK_HEIGHT));
  const largest = Math.max(1, ...groups.map((g) => g.items.length));
  let size = 1;
  while (size < largest && groups.reduce((n, g) => n + Math.ceil(g.items.length / size), 0) > fits) size += 1;
  return size;
}

export function rulerBands(groups: readonly RulerGroup[], availablePx: number): RulerBand[][] {
  const size = filesPerTick(groups, availablePx);
  return groups.map((g) => {
    const bands: RulerBand[] = [];
    for (let i = 0; i < g.items.length; i += size) {
      const items = g.items.slice(i, i + size);
      bands.push({ path: items[0].path, state: bandState(items) });
    }
    return bands;
  });
}

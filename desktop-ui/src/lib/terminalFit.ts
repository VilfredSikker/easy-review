export interface Grid {
  cols: number;
  rows: number;
}

export const MIN_COLS = 20;
export const MIN_ROWS = 4;

export function clampGrid(proposed: { cols: number; rows: number } | undefined): Grid | null {
  if (!proposed || !Number.isFinite(proposed.cols) || !Number.isFinite(proposed.rows)) return null;
  if (proposed.cols < 1 || proposed.rows < 1) return null;
  return { cols: Math.max(MIN_COLS, proposed.cols), rows: Math.max(MIN_ROWS, proposed.rows) };
}

export function sameGrid(a: Grid | null, b: Grid | null): boolean {
  return !!a && !!b && a.cols === b.cols && a.rows === b.rows;
}

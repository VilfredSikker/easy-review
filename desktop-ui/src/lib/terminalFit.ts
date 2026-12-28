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

export interface GridSender {
  push(grid: Grid): void;
  reset(): void;
  cancel(): void;
}

export function createGridSender(send: (grid: Grid) => Promise<unknown>, delayMs: number): GridSender {
  let timer: ReturnType<typeof setTimeout> | null = null;
  let sent: Grid | null = null;
  let generation = 0;
  const cancel = () => {
    if (timer) clearTimeout(timer);
    timer = null;
  };
  return {
    push(grid) {
      cancel();
      timer = setTimeout(() => {
        timer = null;
        if (sameGrid(sent, grid)) return;
        const gen = generation;
        send(grid).then(
          () => {
            if (gen === generation) sent = grid;
          },
          () => {
            if (gen === generation) sent = null;
          },
        );
      }, delayMs);
    },
    reset() {
      generation += 1;
      sent = null;
    },
    cancel,
  };
}

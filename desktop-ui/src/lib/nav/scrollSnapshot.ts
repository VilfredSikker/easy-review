export interface ScrollRestore {
  capture(): number;
  restore(top: number): void;
}

export function scrollSnapshot(getEl: () => HTMLElement | null): ScrollRestore {
  return {
    capture: () => getEl()?.scrollTop ?? 0,
    restore: (top) => {
      const el = getEl();
      if (el) el.scrollTop = top;
    },
  };
}

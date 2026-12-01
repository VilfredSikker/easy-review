type DiffMode = string;

class DiffScrollStore {
  scrollTopByMode = $state<Record<DiffMode, number>>({});
  currentFilePath = $state<string | null>(null);

  setScrollTop(mode: DiffMode, top: number) {
    this.scrollTopByMode[mode] = top;
  }

  getScrollTop(mode: DiffMode): number {
    return this.scrollTopByMode[mode] ?? 0;
  }
}

export const diffScroll = new DiffScrollStore();

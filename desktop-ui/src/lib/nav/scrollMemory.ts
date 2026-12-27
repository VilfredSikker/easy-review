import { createContext } from "svelte";

export const [getScrollMemory, setScrollMemory] = createContext<ScrollMemory>();

export function scrollMemoryKey(tabIdentity: string, page: string): string {
  return `${tabIdentity}|${page}`;
}

export class ScrollMemory {
  private readonly tops = new Map<string, number>();

  recall(key: string): number | undefined {
    return this.tops.get(key);
  }

  keep(el: HTMLElement, key: string | null, restore: boolean): () => void {
    if (key === null) return () => {};
    const top = this.tops.get(key);
    if (restore && top !== undefined) el.scrollTop = top;
    const onScroll = () => this.tops.set(key, el.scrollTop);
    el.addEventListener("scroll", onScroll, { passive: true });
    return () => el.removeEventListener("scroll", onScroll);
  }
}

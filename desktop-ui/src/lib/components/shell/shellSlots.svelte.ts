import { createContext, untrack, type Snippet } from "svelte";

export interface ShellFill {
  banners?: Snippet;
  aside?: Snippet;
}

export class ShellSlots {
  banners = $state.raw<Snippet | null>(null);
  aside = $state.raw<Snippet | null>(null);

  fill(fill: ShellFill): () => void {
    untrack(() => {
      this.banners = fill.banners ?? null;
      this.aside = fill.aside ?? null;
    });
    return () => {
      if (fill.banners && this.banners === fill.banners) this.banners = null;
      if (fill.aside && this.aside === fill.aside) this.aside = null;
    };
  }
}

export const [getShellSlots, setShellSlots] = createContext<ShellSlots>();

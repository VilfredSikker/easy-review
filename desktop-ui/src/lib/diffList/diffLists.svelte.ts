import { createContext } from "svelte";
import { DiffListState, type DiffListName } from "./diffListState";

export type { DiffListName };

interface Mounted {
  name: DiffListName;
  visible: () => boolean;
}

export class DiffLists {
  readonly #states: Record<DiffListName, DiffListState> = { diff: new DiffListState("diff"), tour: new DiffListState("tour") };
  #mounted = $state.raw<readonly Mounted[]>([]);

  list(name: DiffListName): DiffListState {
    return this.#states[name];
  }

  mount(name: DiffListName, visible: () => boolean): () => void {
    const entry: Mounted = { name, visible };
    this.#mounted = [...this.#mounted, entry];
    return () => {
      this.#mounted = this.#mounted.filter((m) => m !== entry);
    };
  }

  activeDiff(): DiffListState {
    const mounted = this.#mounted;
    const shown = mounted.findLast((m) => m.visible()) ?? mounted.at(-1);
    return this.list(shown?.name ?? "diff");
  }
}

export const [getDiffLists, setDiffLists] = createContext<DiffLists>();

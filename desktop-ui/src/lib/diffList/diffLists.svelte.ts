import { createContext } from "svelte";
import { DiffListState } from "./diffListState";

export type DiffListName = "diff" | "tour";

interface Mounted {
  name: DiffListName;
  visible: () => boolean;
}

export class DiffLists {
  readonly #states: Record<DiffListName, DiffListState> = { diff: new DiffListState(), tour: new DiffListState() };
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

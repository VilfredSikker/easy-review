import { untrack } from "svelte";
import { toggled, withAll, without } from "$lib/immutableSet";

const NO_PATHS: ReadonlySet<string> = new Set<string>();

export class DiffFileCollapse {
  #collapsed = $state.raw(NO_PATHS);
  #revision = $state(0);

  get collapsed(): ReadonlySet<string> {
    return this.#collapsed;
  }

  get revision(): number {
    return this.#revision;
  }

  isCollapsed(filePath: string): boolean {
    return this.#collapsed.has(filePath);
  }

  // ADR 0161
  toggle(filePath: string): void {
    untrack(() => this.#commit(toggled(this.#collapsed, filePath)));
  }

  collapse(filePath: string): void {
    untrack(() => {
      if (this.#collapsed.has(filePath)) return;
      this.#commit(withAll(this.#collapsed, [filePath]));
    });
  }

  expand(filePath: string): void {
    untrack(() => {
      if (!this.#collapsed.has(filePath)) return;
      this.#commit(without(this.#collapsed, [filePath]));
    });
  }

  collapseAll(paths: readonly string[]): void {
    untrack(() => {
      if (paths.length === 0) return;
      this.#commit(withAll(this.#collapsed, paths));
    });
  }

  expandAll(): void {
    this.clear();
  }

  clear(): void {
    untrack(() => {
      if (this.#collapsed.size === 0) return;
      this.#commit(NO_PATHS);
    });
  }

  #commit(next: ReadonlySet<string>): void {
    this.#collapsed = next;
    this.#revision++;
  }
}

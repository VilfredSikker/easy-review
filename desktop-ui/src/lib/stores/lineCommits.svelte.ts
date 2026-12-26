import { untrack } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import { fetchLineCommits, lineCommitsCurrent, type LineCommits } from "$lib/lineCommits";

export class LineCommitStore {
  readonly #results = new SvelteMap<string, LineCommits>();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- request bookkeeping nothing renders; reactive, it would make the window effect depend on its own writes
  readonly #asked = new Set<string>();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- request bookkeeping nothing renders, same as `asked`
  readonly #latest = new Map<string, string>();
  #generation = 0;

  get(path: string, cacheKey: string): LineCommits | null {
    const r = this.#results.get(path);
    return r && lineCommitsCurrent(r, path, cacheKey) ? r : null;
  }

  // ADR 0161
  request(path: string, cacheKey: string, fetcher = fetchLineCommits): void {
    untrack(() => {
      this.#latest.set(path, cacheKey);
      if (this.get(path, cacheKey)) return;
      const key = `${path}\0${cacheKey}`;
      if (this.#asked.has(key)) return;
      this.#asked.add(key);
      const gen = this.#generation;
      fetcher(path, cacheKey).then(
        (reply) => this.#settle({ gen, key, path, cacheKey }, reply),
        () => {},
      );
    });
  }

  clear(): void {
    this.#generation++;
    this.#asked.clear();
    this.#latest.clear();
    untrack(() => {
      if (this.#results.size > 0) this.#results.clear();
    });
  }

  #settle(ask: { gen: number; key: string; path: string; cacheKey: string }, reply: LineCommits): void {
    if (ask.gen !== this.#generation) return;
    if (this.#latest.get(ask.path) !== ask.cacheKey) {
      this.#asked.delete(ask.key);
      return;
    }
    if (!lineCommitsCurrent(reply, ask.path, ask.cacheKey)) return;
    this.#results.set(ask.path, reply);
    this.#asked.delete(ask.key);
  }
}

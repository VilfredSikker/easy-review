import { untrack } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import { fetchLineCommits, lineCommitsCurrent, type LineCommits } from "$lib/lineCommits";

const results = new SvelteMap<string, LineCommits>();
// eslint-disable-next-line svelte/prefer-svelte-reactivity -- request bookkeeping nothing renders; reactive, it would make the window effect depend on its own writes
const asked = new Set<string>();
// eslint-disable-next-line svelte/prefer-svelte-reactivity -- request bookkeeping nothing renders, same as `asked`
const latest = new Map<string, string>();
let generation = 0;

function get(path: string, cacheKey: string): LineCommits | null {
  const r = results.get(path);
  return r && lineCommitsCurrent(r, path, cacheKey) ? r : null;
}

function request(path: string, cacheKey: string, fetcher = fetchLineCommits): void {
  untrack(() => {
    latest.set(path, cacheKey);
    if (get(path, cacheKey)) return;
    const key = `${path}\0${cacheKey}`;
    if (asked.has(key)) return;
    asked.add(key);
    const gen = generation;
    fetcher(path, cacheKey).then(
      (reply) => {
        if (gen !== generation) return;
        if (latest.get(path) !== cacheKey) {
          asked.delete(key);
          return;
        }
        if (!lineCommitsCurrent(reply, path, cacheKey)) return;
        results.set(path, reply);
        asked.delete(key);
      },
      () => {},
    );
  });
}

function clear(): void {
  generation++;
  asked.clear();
  latest.clear();
  untrack(() => {
    if (results.size > 0) results.clear();
  });
}

export const lineCommitStore = {
  get,
  request,
  clear,
};

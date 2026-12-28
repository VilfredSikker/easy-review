const identitiesByRows = new WeakMap<ReadonlyArray<{ identity: string }>, ReadonlySet<string>>();

export function rowIdentities(rows: ReadonlyArray<{ identity: string }>): ReadonlySet<string> {
  let ids = identitiesByRows.get(rows);
  if (!ids) {
    const set = new Set<string>();
    for (const r of rows) set.add(r.identity);
    ids = set;
    identitiesByRows.set(rows, ids);
  }
  return ids;
}

export function withoutHeights(
  stored: ReadonlyMap<string, number>,
  identities: readonly string[],
): Map<string, number> | null {
  if (!identities.some((identity) => stored.has(identity))) return null;
  const gone = new Set(identities);
  return new Map([...stored].filter(([identity]) => !gone.has(identity)));
}

export class RowHeightQueue {
  #pending = new Map<string, number>();
  #held = false;

  get size(): number {
    return this.#pending.size;
  }

  offer(
    identity: string,
    px: number,
    stored: ReadonlyMap<string, number>,
    estimatePx: number | undefined,
    hold = false,
  ): boolean {
    if (hold) this.#held = true;
    const current = this.#pending.get(identity) ?? stored.get(identity) ?? estimatePx;
    if (current === px) return false;
    this.#pending.set(identity, px);
    return !this.#held;
  }

  release(): boolean {
    this.#held = false;
    return this.#pending.size > 0;
  }

  drainInto(
    stored: ReadonlyMap<string, number>,
    valid?: ReadonlySet<string>,
  ): Map<string, number> | null {
    if (this.#pending.size === 0) return null;
    const pending = this.#pending;
    this.#pending = new Map();
    let next: Map<string, number> | null = null;
    for (const [id, px] of pending) {
      if (valid && !valid.has(id)) continue;
      next ??= new Map(stored);
      next.set(id, px);
    }
    return next;
  }
}

export function pruneHeights(
  stored: ReadonlyMap<string, number>,
  rows: ReadonlyArray<{ identity: string }>,
): Map<string, number> | null {
  if (stored.size === 0) return null;
  const valid = rowIdentities(rows);
  const next = new Map<string, number>();
  stored.forEach((v, k) => {
    if (valid.has(k)) next.set(k, v);
  });
  return next.size === stored.size ? null : next;
}

export interface ObserverLike<E> {
  observe(el: E): void;
  unobserve(el: E): void;
}

export interface ObserveChurn {
  added: number;
  removed: number;
  refreshed: number;
}

export class ObservedRows<E> {
  #seen = new Map<E, number | undefined>();
  #epoch: number | null = null;

  sync(
    observer: ObserverLike<E>,
    current: Iterable<readonly [E, number | undefined]>,
    epoch: number,
  ): ObserveChurn {
    const churn: ObserveChurn = { added: 0, removed: 0, refreshed: 0 };
    const fresh = this.#epoch !== epoch;
    this.#epoch = epoch;
    const next = new Map<E, number | undefined>();
    for (const [el, estimate] of current) {
      next.set(el, estimate);
      if (!this.#seen.has(el)) {
        observer.observe(el);
        churn.added++;
      } else if (fresh || this.#seen.get(el) !== estimate) {
        observer.unobserve(el);
        observer.observe(el);
        churn.refreshed++;
      }
    }
    for (const el of this.#seen.keys()) {
      if (!next.has(el)) {
        observer.unobserve(el);
        churn.removed++;
      }
    }
    this.#seen = next;
    return churn;
  }

  clear(): void {
    this.#seen.clear();
    this.#epoch = null;
  }
}

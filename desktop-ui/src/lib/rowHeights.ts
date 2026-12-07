export class RowHeightQueue {
  #pending = new Map<string, number>();

  get size(): number {
    return this.#pending.size;
  }

  offer(
    identity: string,
    px: number,
    stored: ReadonlyMap<string, number>,
    estimatePx: number | undefined,
  ): boolean {
    const current = this.#pending.get(identity) ?? stored.get(identity) ?? estimatePx;
    if (current === px) return false;
    const wasEmpty = this.#pending.size === 0;
    this.#pending.set(identity, px);
    return wasEmpty;
  }

  drainInto(stored: ReadonlyMap<string, number>): Map<string, number> | null {
    if (this.#pending.size === 0) return null;
    const next = new Map(stored);
    for (const [id, px] of this.#pending) next.set(id, px);
    this.#pending = new Map();
    return next;
  }
}

export function pruneHeights(
  stored: ReadonlyMap<string, number>,
  rows: ReadonlyArray<{ identity: string }>,
): Map<string, number> | null {
  if (stored.size === 0) return null;
  const valid = new Set<string>();
  for (const r of rows) valid.add(r.identity);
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

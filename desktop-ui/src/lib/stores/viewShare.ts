function isPlain(value: unknown): value is Record<string, unknown> {
  if (value === null || typeof value !== "object" || Array.isArray(value)) return false;
  const proto: unknown = Object.getPrototypeOf(value);
  return proto === Object.prototype || proto === null;
}

export function shallowEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (!isPlain(a) || !isPlain(b)) return false;
  const keys = Object.keys(a);
  if (keys.length !== Object.keys(b).length) return false;
  return keys.every((key) => Object.hasOwn(b, key) && a[key] === b[key]);
}

export function shareArray<T>(prev: readonly T[], next: readonly T[]): readonly T[] {
  if (prev === next) return prev;
  let same = prev.length === next.length;
  let out: T[] | null = null;
  for (let i = 0; i < next.length; i += 1) {
    const kept = i < prev.length && shallowEqual(prev[i], next[i]) ? prev[i] : next[i];
    if (kept !== next[i]) {
      out ??= next.slice();
      out[i] = kept;
    }
    if (kept !== prev[i]) same = false;
  }
  if (same) return prev;
  return out ?? next;
}

function shareValue(prev: unknown, next: unknown): unknown {
  if (prev === next) return prev;
  if (Array.isArray(prev) && Array.isArray(next)) return shareArray(prev, next);
  return shallowEqual(prev, next) ? prev : next;
}

export interface Shared<T> {
  view: T;
  changed: string[];
}

export function shareUnchanged<T extends object>(prev: T | null, next: T): Shared<T> {
  if (prev === null) return { view: next, changed: Object.keys(next) };
  const before = prev as Record<string, unknown>;
  const after = next as Record<string, unknown>;
  const changed: string[] = [];
  const out: Record<string, unknown> = {};
  for (const key of Object.keys(after)) {
    const value = shareValue(before[key], after[key]);
    out[key] = value;
    if (value !== before[key] || !Object.hasOwn(before, key)) changed.push(key);
  }
  for (const key of Object.keys(before)) if (!Object.hasOwn(after, key)) changed.push(key);
  if (changed.length === 0) return { view: prev, changed };
  return { view: out as T, changed };
}

export function rebuildView<T extends object>(prev: T | null, overlays: readonly ((view: T) => T)[], base: T): Shared<T> {
  return shareUnchanged(prev, overlays.reduce((view, overlay) => overlay(view), base));
}

export function countKept<T>(prev: readonly T[] | undefined, next: readonly T[]): number {
  if (!prev) return 0;
  const held = new Set(prev);
  return next.reduce((n, item) => (held.has(item) ? n + 1 : n), 0);
}

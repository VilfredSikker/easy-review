// Copy-on-write Set helpers for `$state` that is replaced, never mutated in
// place. Assigning a fresh Set is what triggers the update, so these stay
// plain Sets rather than SvelteSets.

export function toggled<T>(set: ReadonlySet<T>, value: T): Set<T> {
  const next = new Set(set);
  if (next.has(value)) next.delete(value);
  else next.add(value);
  return next;
}

export function withAll<T>(set: ReadonlySet<T>, values: Iterable<T>): Set<T> {
  const next = new Set(set);
  for (const v of values) next.add(v);
  return next;
}

export function without<T>(set: ReadonlySet<T>, values: Iterable<T>): Set<T> {
  const next = new Set(set);
  for (const v of values) next.delete(v);
  return next;
}

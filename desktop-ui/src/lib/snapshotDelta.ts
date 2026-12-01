import type { AppSnapshot, FileSnapshot } from "$lib/types";

export interface ResolveOmittedStats {
  reused: number;
  refetch: number;
}

export function resolveOmittedHunks(
  prev: AppSnapshot | null,
  next: AppSnapshot,
): ResolveOmittedStats {
  const stats: ResolveOmittedStats = { reused: 0, refetch: 0 };
  if (!next.files?.length) return stats;

  let prevByPath: Map<string, FileSnapshot> | null = null;
  for (const f of next.files) {
    if (!f.hunks_omitted) continue;
    f.hunks_omitted = false;
    if (prevByPath === null) {
      prevByPath = new Map();
      for (const p of prev?.files ?? []) prevByPath.set(p.path, p);
    }
    const p = prevByPath.get(f.path);
    if (
      p &&
      !p.is_lazy_stub &&
      p.hunks.length > 0 &&
      p.delta_key !== undefined &&
      p.delta_key === f.delta_key
    ) {
      f.hunks = p.hunks;
      stats.reused++;
    } else {
      f.hunks = [];
      f.is_lazy_stub = true;
      stats.refetch++;
    }
  }
  return stats;
}

import type { TriageSnapshot } from "$lib/types";

export function triageRecommendedPaths(
  triage: TriageSnapshot | null | undefined,
): string[] {
  if (!triage || !triage.fresh) return [];
  const seen = new Set<string>();
  const paths: string[] = [];
  for (const pf of triage.priority_files) {
    if (pf.path && !seen.has(pf.path)) {
      seen.add(pf.path);
      paths.push(pf.path);
    }
  }
  return paths;
}

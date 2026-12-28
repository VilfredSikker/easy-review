import type { PrRow } from "$lib/protocol/generated/PrRow";
import type { Prs } from "$lib/protocol/generated/Prs";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { PrInfo, ProjectView, TabSummary } from "$lib/pageTypes";
import { JOBS } from "./annotationsAdapter";
import type { ResourceStore } from "./resourceStore";

// ADR 0181
export function prsKey(remote: string): ResourceKey {
  return { kind: "prs", remote };
}

export function prListRefreshing(store: Pick<ResourceStore, "get">): boolean {
  const held = store.get(JOBS)?.value;
  return held?.kind === "jobs" && held.pr_list_refresh;
}

export const PR_CACHE_TTL_MS = 10 * 60 * 1000;

export function prInfo(row: PrRow): PrInfo {
  return {
    number: row.number,
    title: row.title,
    head_ref: row.headRef,
    state: row.state as PrInfo["state"],
    is_draft: row.isDraft,
    author: row.author,
    assignees: row.assignees,
    reviewers: row.reviewers,
    checks_state: row.checksState as PrInfo["checks_state"],
    review_decision: row.reviewDecision as PrInfo["review_decision"],
    merged_at: row.mergedAt,
    approved_by_me: row.approvedByMe,
    base_ref: row.baseRef,
    head_oid: row.headOid,
    updated_at: row.updatedAt,
  };
}

export function prCacheAge(
  project: Pick<ProjectView, "remote" | "remote_only">,
  fetchedAtMs: number | null,
  nowMs: number,
): { pr_cache_stale: boolean; pr_cache_age_ms: number | null } {
  if (project.remote_only || !project.remote) return { pr_cache_stale: false, pr_cache_age_ms: null };
  if (fetchedAtMs === null) return { pr_cache_stale: true, pr_cache_age_ms: null };
  const age = Math.max(0, nowMs - fetchedAtMs);
  return { pr_cache_stale: age > PR_CACHE_TTL_MS, pr_cache_age_ms: age };
}

export type ProjectPrFields = Pick<
  ProjectView,
  | "saved_prs"
  | "my_prs"
  | "prs_to_review"
  | "recent_prs"
  | "recently_merged"
  | "dismissed_prs"
  | "pr_cache_stale"
  | "pr_cache_age_ms"
>;

export function projectPrFields(
  project: Pick<ProjectView, "id" | "remote" | "remote_only">,
  prs: Prs | undefined,
  nowMs: number,
): ProjectPrFields {
  const lists = prs?.projects.find((entry) => entry.project === project.id);
  const byNumber = new Map((prs?.rows ?? []).map((row) => [row.number, row]));
  const rows = (ids: readonly number[] | undefined): PrInfo[] =>
    (ids ?? []).flatMap((n) => {
      const row = byNumber.get(n);
      return row ? [prInfo(row)] : [];
    });
  const age = prs
    ? prCacheAge(project, prs.fetchedAtMs, nowMs)
    : { pr_cache_stale: false, pr_cache_age_ms: null };
  return {
    saved_prs: rows(lists?.saved),
    my_prs: rows(lists?.mine),
    prs_to_review: rows(lists?.toReview),
    recent_prs: rows(lists?.recent),
    recently_merged: rows(lists?.recentlyMerged),
    dismissed_prs: [...(lists?.dismissed ?? [])],
    ...age,
  };
}

// ADR 0181
export function detectPrNumber(
  tab: Pick<TabSummary, "kind" | "pr_number"> | undefined,
  branch: string | null | undefined,
  remotes: Iterable<Prs>,
): number | null {
  if (tab?.pr_number != null) return tab.pr_number;
  if (tab?.kind === "remote_pr" || !branch) return null;
  let first: number | null = null;
  for (const prs of remotes) {
    for (const row of prs.rows) {
      if (row.headRef !== branch) continue;
      if (row.state === "OPEN") return row.number;
      first ??= row.number;
    }
  }
  return first;
}

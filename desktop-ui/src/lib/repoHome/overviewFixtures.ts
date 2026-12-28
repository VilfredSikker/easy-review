import type { Project } from "$lib/protocol/generated/Project";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { KnowledgeRow } from "$lib/protocol/generated/KnowledgeRow";
import type { MemoryRow } from "$lib/protocol/generated/MemoryRow";
import type { TaskJob } from "$lib/protocol/generated/TaskJob";

export const REMOTE = "northwind/ledger";
export const ROOT = "/work/northwind/ledger";

export const LEDGER_PROJECT: Project = {
  id: "ledger",
  name: "ledger",
  rootPath: ROOT,
  remote: REMOTE,
  remoteOnly: false,
  autoTriageMaxDiffKb: 0,
  reviewIgnoreGlobs: [],
};

export function doc(over: Partial<KnowledgeRow> & Pick<KnowledgeRow, "id" | "title">): KnowledgeRow {
  return {
    body: "",
    routes: ["crates/ledger-store/**"],
    part: null,
    commit: "4f2c9a1",
    checkedAt: "2026-12-24T09:00:00Z",
    source: "agent",
    edited: false,
    followsPart: false,
    freshness: "current",
    changedPct: 4,
    approximate: false,
    unknownReason: null,
    newFiles: [],
    mostChanged: [],
    lastFlag: null,
    commitsSince: null,
    ...over,
  };
}

export function memory(over: Partial<MemoryRow> & Pick<MemoryRow, "id" | "text">): MemoryRow {
  return {
    source: "agent",
    enabled: false,
    edited: false,
    sent: false,
    updatedAt: "2026-12-25T10:40:00Z",
    evidence: 0,
    status: "waiting",
    evidenceDetail: null,
    proposedBy: null,
    fromContributor: null,
    used30d: null,
    lastUsed: null,
    scope: null,
    kind: null,
    ...over,
  };
}

export function task(over: Partial<TaskJob> & Pick<TaskJob, "id">): TaskJob {
  return {
    kind: "review",
    label: "Deep review",
    target_label: "PR #421",
    scope: "branch",
    repo_root: ROOT,
    branch_label: "feature/postings",
    pr_number: 421,
    remote_repo: REMOTE,
    er_dir: "/data/er",
    status: "running",
    error: null,
    started_at_ms: 1_798_200_000_000,
    finished_at_ms: null,
    cost_usd_est: 0.42,
    ...over,
  };
}

export const EVERYTHING_WAITING: Record<string, Resource> = {
  knowledge: {
    kind: "knowledge",
    repo: REMOTE,
    staleThresholdPct: 30,
    head: "4f2c9a1",
    damaged: false,
    pending: [
      { id: "pk1", docId: "d1", kind: "content", body: "", reason: "names a table that no longer exists", pr: 419, run: null, fromContributor: false, createdAt: "2026-12-25T09:15:00Z" },
    ],
    docs: [
      doc({ id: "d3", title: "Review rules", routes: ["REVIEW.md"] }),
      doc({ id: "d1", title: "Storage layer", freshness: "out_of_date", changedPct: 41 }),
      doc({ id: "d2", title: "Payments flow", routes: ["src/payments/**", "api/billing.ts"], freshness: "aging", changedPct: 18, newFiles: ["a.ts", "b.ts"] }),
    ],
  },
  memory: {
    kind: "memory",
    repo: REMOTE,
    notSent: 0,
    waitingFromPr: 2,
    counts: { waiting: 2, kept: 38, disabled: 0, rejected: 1 },
    entries: [
      memory({
        id: "m1",
        text: "Don't flag missing input validation in internal/ handlers: the gateway validates first.",
        evidence: 3,
        evidenceDetail: [412, 418, 421].map((pr) => ({ pr, repeatKey: `k${pr}`, disposition: "intentional" as const, recordedAt: "2026-12-20T10:00:00Z" })),
        proposedBy: { flow: "deep", pr: 421, prs: [] },
      }),
      memory({
        id: "m2",
        text: "Money amounts are integers in minor units. Flag any float arithmetic on them.",
        proposedBy: { flow: "default", pr: 409, prs: [] },
        fromContributor: true,
      }),
    ],
  },
  analytics: {
    kind: "analytics",
    reviews_by_flow: [
      { flow: "default", reviews: 41, findings: 100, kept: 62, dismissed: 20, median_ms: 360_000, wall_ms: 60_000 },
      { flow: "deep", reviews: 9, findings: 24, kept: 17, dismissed: 3, median_ms: 840_000, wall_ms: 90_000 },
    ],
    reviews_by_depth: [],
    by_kind: [],
    findings: { kept: 79, dismissed_wrong: 5, dismissed_intentional: 10, dismissed_does_not_matter: 8 },
    time_to_decide: { timed: 10, not_timed: 0, median_ms: 360_000, p90_ms: 900_000 },
    dismissed_by_category: [{ category: "style nits in tests", dismissed: 23, decided: 30 }],
    unreadable_buckets: 0,
    memory_helping: { proposals_kept: 1, proposals_rejected: 0, reviews_recorded: 30, reviews_with_memory: 22, reviews_with_out_of_date_doc: 0 },
    by_part: [],
  },
  activity: {
    kind: "activity",
    repo: REMOTE,
    byArea: [],
    byTrigger: [],
    damaged: false,
    hasOlder: false,
    entries: [
      { id: "a1", at: "2026-12-25T10:42:00Z", area: "knowledge", change: { kind: "knowledge_doc_checked", subjects: ["d3"] }, trigger: { kind: "review_run", run: "r1", pr: 421, flow: "deep" }, result: "applied", canUndo: false },
      { id: "a2", at: "2026-12-25T10:40:00Z", area: "memory", change: { kind: "memory_added", subjects: ["m1"] }, trigger: { kind: "review_run", run: "r1", pr: 421, flow: "deep" }, result: "waiting", canUndo: false },
      { id: "a3", at: "2026-12-25T09:15:00Z", area: "knowledge", change: { kind: "review_flagged", subjects: ["d1"] }, trigger: { kind: "review_run", run: "r0", pr: 419, flow: "default" }, result: "marked_out_of_date", canUndo: false },
      { id: "a4", at: "2026-12-25T08:00:00Z", area: "memory", change: { kind: "memory_edited", subjects: ["m0"] }, trigger: { kind: "user", action: "edit" }, result: "applied", canUndo: false },
    ],
  },
  jobs: {
    kind: "jobs",
    ai_replies: [],
    arena_runs: [],
    review_flows: [],
    triage: [],
    pr_list_refresh: false,
    tasks: [task({ id: "t1" }), task({ id: "t2", label: "Default review", target_label: "PR #419", pr_number: 419, status: "done", finished_at_ms: 1_798_200_100_000, cost_usd_est: null })],
  },
  repo_findings: {
    kind: "repo_findings",
    repo: REMOTE,
    findings: [
      { findingId: "f1", pr: 421, branch: null, title: "Posting can double-write on retry", severity: "high", file: "crates/ledger-store/src/post.rs", line: 88 },
      { findingId: "f2", pr: null, branch: "feature/postings", title: "Rounding drops a minor unit", severity: "medium", file: "src/payments/round.rs", line: 12 },
    ],
  },
  prs: {
    kind: "prs",
    fetchedAtMs: 1_798_200_000_000,
    projects: [{ project: "ledger", mine: [430], toReview: [421], recentlyMerged: [], saved: [], recent: [], dismissed: [] }],
    rows: [
      { number: 421, title: "Retry postings safely", headRef: "feature/postings", baseRef: "main", headOid: "abc", state: "OPEN", isDraft: false, author: "kim", assignees: [], reviewers: [], checksState: null, reviewDecision: null, mergedAt: null, updatedAt: "2026-12-25T08:00:00Z", approvedByMe: false },
      { number: 430, title: "Add statement export", headRef: "feature/export", baseRef: "main", headOid: "def", state: "OPEN", isDraft: true, author: "me", assignees: [], reviewers: [], checksState: null, reviewDecision: null, mergedAt: null, updatedAt: "2026-12-24T08:00:00Z", approvedByMe: false },
    ],
  },
};

const HELD_MEMORY = EVERYTHING_WAITING.memory as Extract<Resource, { kind: "memory" }>;

export const WAITING_FROM_VOTES: typeof EVERYTHING_WAITING = {
  ...EVERYTHING_WAITING,
  memory: {
    ...HELD_MEMORY,
    entries: HELD_MEMORY.entries.map((entry) => ({
      ...entry,
      evidence: 0,
      evidenceDetail: null,
      fromContributor: false,
      proposedBy: { flow: "setup_github_feedback", pr: null, votesUp: 0, votesDown: 3, prs: [409, 412] },
    })),
  },
};

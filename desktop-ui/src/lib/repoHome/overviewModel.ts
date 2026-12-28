import type { AnalyticsView } from "$lib/components/overview/overviewAnalytics";
import type { Activity } from "$lib/protocol/generated/Activity";
import type { ActivityResult } from "$lib/protocol/generated/ActivityResult";
import type { ActivityRow } from "$lib/protocol/generated/ActivityRow";
import type { Freshness } from "$lib/protocol/generated/Freshness";
import type { Knowledge } from "$lib/protocol/generated/Knowledge";
import type { KnowledgeRow } from "$lib/protocol/generated/KnowledgeRow";
import type { Memory } from "$lib/protocol/generated/Memory";
import type { MemoryHelping } from "$lib/protocol/generated/MemoryHelping";
import type { MemoryRow } from "$lib/protocol/generated/MemoryRow";
import type { PrRow } from "$lib/protocol/generated/PrRow";
import type { Prs } from "$lib/protocol/generated/Prs";
import type { RepoFindingRow } from "$lib/protocol/generated/RepoFindingRow";
import type { RepoFindings } from "$lib/protocol/generated/RepoFindings";
import type { TaskJob } from "$lib/protocol/generated/TaskJob";
import type { PillTone } from "$lib/pillTone";
import { githubVotesLine, isFromGithubVotes } from "$lib/components/repoHome/memory/memoryPageModel";
import { shortAge } from "$lib/relativeTime";

export const KNOWLEDGE_LIMIT = 6;
export const MEMORY_LIMIT = 3;
export const CHANGES_LIMIT = 5;
export const FINDINGS_LIMIT = 5;
export const PR_LIMIT = 5;
export const RUNS_LIMIT = 8;

export interface KnowledgeLine {
  id: string;
  title: string;
  routes: string;
  freshness: Freshness;
  label: string;
  tone: PillTone;
  detail: string;
  refreshable: boolean;
}

export interface KnowledgeCardView {
  rows: KnowledgeLine[];
  total: number;
  pending: number;
  damaged: boolean;
}

export interface MemoryProposalView {
  id: string;
  text: string;
  provenance: string;
  fromContributor: boolean;
}

export interface MemoryCardView {
  waiting: MemoryProposalView[];
  waitingTotal: number;
  fromVotes: string | null;
  footer: string;
}

export interface AnalyticsCardView {
  flows: { flow: string; reviews: number; kept: string; timeToDecide: string }[];
  mostDismissed: { category: string; dismissed: number } | null;
}

export interface ChangeLine {
  id: string;
  when: string;
  text: string;
  result: string;
  tone: PillTone;
}

export interface RunLine {
  id: string;
  label: string;
  target: string;
  state: string;
  tone: PillTone;
  cost: string;
}

export interface FindingLine {
  key: string;
  severity: string;
  tone: PillTone;
  title: string;
  where: string;
  source: string;
  row: RepoFindingRow;
}

export interface FindingsCardView {
  rows: FindingLine[];
  total: number;
}

export interface PrLine {
  number: number;
  title: string;
  meta: string;
}

export interface PrCardView {
  toReview: PrLine[];
  mine: PrLine[];
  toReviewTotal: number;
  mineTotal: number;
}

export interface OverviewView {
  neverSetUp: boolean;
  local: boolean;
  knowledge: KnowledgeCardView | null;
  memory: MemoryCardView | null;
  analytics: AnalyticsCardView | null;
  changes: ChangeLine[] | null;
  runs: RunLine[] | null;
  findings: FindingsCardView | null;
  prs: PrCardView | null;
}

const FRESHNESS: Record<Freshness, { label: string; tone: PillTone; rank: number }> = {
  out_of_date: { label: "Out of date", tone: "risk-high", rank: 0 },
  aging: { label: "Aging", tone: "warning", rank: 1 },
  unknown: { label: "Unknown", tone: "neutral", rank: 2 },
  current: { label: "Current", tone: "success", rank: 3 },
};

function capitalized(text: string): string {
  return `${text.charAt(0).toUpperCase()}${text.slice(1)}`;
}

function plural(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

export function knowledgeDetail(doc: KnowledgeRow): string {
  if (doc.freshness === "unknown") return doc.unknownReason ?? "";
  const pct = `${doc.approximate ? "about " : ""}${doc.changedPct}%`;
  const added = doc.newFiles.length > 0 ? `, ${plural(doc.newFiles.length, "new file")}` : "";
  return `${pct} of routed lines changed${added}`;
}

export function knowledgeCard(data: Knowledge): KnowledgeCardView {
  const sorted = [...data.docs].sort((a, b) => FRESHNESS[a.freshness].rank - FRESHNESS[b.freshness].rank);
  return {
    total: data.docs.length,
    pending: data.pending.length,
    damaged: data.damaged,
    rows: sorted.slice(0, KNOWLEDGE_LIMIT).map((doc) => ({
      id: doc.id,
      title: doc.title,
      routes: doc.routes.join(", "),
      freshness: doc.freshness,
      label: FRESHNESS[doc.freshness].label,
      tone: FRESHNESS[doc.freshness].tone,
      detail: knowledgeDetail(doc),
      refreshable: doc.freshness === "aging" || doc.freshness === "out_of_date",
    })),
  };
}

function prList(prs: (number | null)[]): string {
  const numbers = [...new Set(prs.filter((pr): pr is number => pr !== null))];
  return numbers.map((pr) => `#${pr}`).join(", ");
}

export function provenance(row: MemoryRow): string {
  const votes = githubVotesLine(row);
  if (votes) return votes;
  const parts: string[] = [];
  const detail = row.evidenceDetail ?? [];
  const count = row.evidence || detail.length;
  if (count > 0) {
    const dismissed = detail.length > 0 && detail.every((item) => item.disposition !== "fixed");
    const from = prList(detail.map((item) => item.pr));
    parts.push(`From ${plural(count, dismissed ? "dismissed finding" : "finding")}${from ? ` on PR ${from}` : ""}`);
  }
  const by = row.proposedBy;
  if (by) parts.push(`${by.flow} review${by.pr === null ? "" : ` on PR #${by.pr}`}`);
  if (parts.length > 0) return capitalized(parts.join(" · "));
  if (row.source === "learned") return "Learned from repeated dismissals";
  return row.source === "agent" ? "Proposed by an agent" : "Proposed, not yet kept";
}

export function memoryCard(data: Memory, helping: MemoryHelping | null): MemoryCardView {
  const waiting = data.entries.filter((entry) => entry.status === "waiting");
  const kept = `${plural(data.counts.kept, "entry", "entries")} kept`;
  const used =
    helping && helping.reviews_recorded > 0
      ? ` · used in ${helping.reviews_with_memory} of ${plural(helping.reviews_recorded, "recorded review")} in the last 30 days`
      : "";
  const fromVotes = waiting.filter(isFromGithubVotes).length;
  return {
    waitingTotal: data.counts.waiting,
    fromVotes: fromVotes > 0 ? `${fromVotes} waiting from GitHub votes` : null,
    footer: `${kept}${used}`,
    waiting: waiting.slice(0, MEMORY_LIMIT).map((row) => ({
      id: row.id,
      text: row.text,
      provenance: provenance(row),
      fromContributor: row.fromContributor === true,
    })),
  };
}

export function analyticsCard(view: AnalyticsView | null): AnalyticsCardView | null {
  if (!view) return null;
  const top = view.categories.reduce<AnalyticsView["categories"][number] | null>(
    (best, row) => (row.dismissed > (best?.dismissed ?? 0) ? row : best),
    null,
  );
  return {
    flows: view.flows.map(({ flow, reviews, kept, timeToDecide }) => ({ flow, reviews, kept, timeToDecide })),
    mostDismissed: top ? { category: top.category, dismissed: top.dismissed } : null,
  };
}

const RESULTS: Record<ActivityResult, { label: string; tone: PillTone }> = {
  applied: { label: "Applied", tone: "success" },
  waiting: { label: "Waiting for you", tone: "warning" },
  kept: { label: "Kept", tone: "success" },
  kept_after_edit: { label: "Kept after edit", tone: "success" },
  rejected: { label: "Rejected", tone: "neutral" },
  marked_out_of_date: { label: "Marked out of date", tone: "risk-high" },
  undone: { label: "Undone", tone: "neutral" },
  invalid: { label: "Invalid", tone: "risk-high" },
};

const CHANGES: Record<string, string> = {
  memory_added: "proposed a memory entry",
  memory_edited: "edited memory",
  memory_enabled: "turned a memory entry on",
  memory_disabled: "turned a memory entry off",
  memory_deleted: "deleted a memory entry",
  memory_changed: "changed memory",
  knowledge_proposed: "proposed knowledge changes",
  knowledge_doc_added: "added a knowledge doc",
  knowledge_doc_edited: "edited a knowledge doc",
  knowledge_doc_deleted: "deleted a knowledge doc",
  knowledge_doc_checked: "confirmed a knowledge doc",
  knowledge_routes_followed: "moved doc routes with their part",
  knowledge_part_followed: "made a doc follow its part",
  knowledge_refresh_offered: "offered to refresh knowledge",
  setup_offered: "offered to run setup again",
  setup_written: "wrote setup results",
  setup_undone: "undid a setup run",
  risk_rules_written: "wrote risk rules",
  head_moved: "saw the default branch move",
  doc_out_of_date: "found a doc out of date",
  review_flagged: "flagged a knowledge doc",
  instruction_file_changed: "saw an instruction file change",
  proposals_invalid: "sent proposals that could not be read",
  map_extracted: "extracted the er Map",
  map_imported: "imported the er Map",
  map_extract_failed: "could not extract the er Map",
};

function sentenceStart(row: ActivityRow): string {
  const trigger = row.trigger;
  switch (trigger.kind) {
    case "review_run":
      return `${capitalized(trigger.flow)} review${trigger.pr === null ? "" : ` on PR #${trigger.pr}`}`;
    case "setup_run":
      return "Setup run";
    case "watcher":
      return "Watcher";
    case "map_extract":
      return "er Map";
    case "mcp":
      return `MCP ${trigger.tool}`;
    case "user":
      return "You";
  }
}

export function activityLines(data: Activity, docs: readonly KnowledgeRow[], now: number): ChangeLine[] {
  const titles = new Map(docs.map((doc) => [doc.id, doc.title]));
  return data.entries
    .filter((row) => row.trigger.kind !== "user")
    .slice(0, CHANGES_LIMIT)
    .map((row) => {
      const named = row.change.subjects.flatMap((id) => titles.get(id) ?? []);
      const what = CHANGES[row.change.kind] ?? row.change.kind.replaceAll("_", " ");
      const result = RESULTS[row.result];
      return {
        id: row.id,
        when: shortAge(row.at, now),
        text: `${sentenceStart(row)} ${what}${named.length > 0 ? `: ${named.join(", ")}` : ""}`,
        result: result.label,
        tone: result.tone,
      };
    });
}

export function costLabel(cost: number | null): string {
  if (cost === null) return "—";
  return cost > 0 && cost < 0.01 ? "est. <$0.01" : `est. $${cost.toFixed(2)}`;
}

const STATES: Record<string, { label: string; tone: PillTone }> = {
  queued: { label: "Queued", tone: "neutral" },
  running: { label: "Running", tone: "info" },
  done: { label: "Finished", tone: "success" },
  failed: { label: "Failed", tone: "risk-high" },
};

export function belongsTo(task: TaskJob, repo: { remote: string; root: string }): boolean {
  if (task.remote_repo) return task.remote_repo.toLowerCase() === repo.remote.toLowerCase();
  return repo.root !== "" && task.repo_root === repo.root;
}

export function runRows(tasks: readonly TaskJob[], repo: { remote: string; root: string }): RunLine[] {
  return tasks
    .filter((task) => belongsTo(task, repo))
    .slice(0, RUNS_LIMIT)
    .map((task) => {
      const state = STATES[task.status] ?? { label: task.status, tone: "neutral" as const };
      return {
        id: task.id,
        label: task.label,
        target: task.target_label,
        state: state.label,
        tone: state.tone,
        cost: costLabel(task.cost_usd_est),
      };
    });
}

const SEVERITY_TONES: Record<string, PillTone> = { high: "risk-high", medium: "risk-med", low: "risk-low" };

export function findingsCard(data: RepoFindings): FindingsCardView {
  return {
    total: data.findings.length,
    rows: data.findings.slice(0, FINDINGS_LIMIT).map((row) => ({
      key: `${row.pr ?? row.branch ?? ""}:${row.findingId}:${row.file}`,
      severity: row.severity,
      tone: SEVERITY_TONES[row.severity] ?? "neutral",
      title: row.title,
      where: row.line === null ? row.file : `${row.file}:${row.line}`,
      source: row.pr === null ? (row.branch ?? "") : `PR #${row.pr}`,
      row,
    })),
  };
}

export function prCard(data: Prs, projectId: string): PrCardView {
  const lists = data.projects.find((entry) => entry.project === projectId);
  const byNumber = new Map(data.rows.map((row) => [row.number, row]));
  const rows = (ids: readonly number[]): PrRow[] => ids.flatMap((id) => byNumber.get(id) ?? []);
  const line = (row: PrRow, showAuthor: boolean): PrLine => ({
    number: row.number,
    title: row.title,
    meta: [showAuthor ? row.author : "", row.isDraft ? "draft" : ""].filter(Boolean).join(" · "),
  });
  const toReview = rows(lists?.toReview ?? []);
  const mine = rows(lists?.mine ?? []);
  return {
    toReview: toReview.slice(0, PR_LIMIT).map((row) => line(row, true)),
    mine: mine.slice(0, PR_LIMIT).map((row) => line(row, false)),
    toReviewTotal: toReview.length,
    mineTotal: mine.length,
  };
}

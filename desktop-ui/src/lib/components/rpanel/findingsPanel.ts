import type { Confidence, FlatFinding } from "$lib/pageTypes";
import type { OpenFindingCounts, ReviewRoundLine, StepBackCard } from "$lib/types";
import { findingDrawable, findingPassesTrust, TRUST_RANK } from "$lib/diffAnnotations";
import {
  ALL_REVIEWERS,
  EMPTY_FINDINGS_STATUS,
  filterByAgent,
  uniqueAgentLabels,
  type AgentFilter,
} from "$lib/aiReviewAgents";

export type Severity = FlatFinding["severity"];
export type SeverityFilter = "all" | Severity;

export const SEVERITIES: readonly Severity[] = ["high", "med", "low"];

const SEVERITY_ORDER: Record<Severity, number> = { high: 0, med: 1, low: 2 };

export interface FindingsPanelView {
  rows: FlatFinding[];
  ownRows: FlatFinding[];
  preExistingRows: FlatFinding[];
  /** Open findings per severity, before the gate and the tile filter: a tile
   *  counts what clicking it would show, not what is already shown. */
  counts: Record<Severity, number>;
  openCount: number;
  fileCount: number;
  resolvedCount: number;
  /** Open rows matching the tile filter that the gate holds back. Said out
   *  loud because a list that is quietly shorter is how people stop trusting it. */
  gatedCount: number;
}

export interface FindingsPanelOpts {
  severity: SeverityFilter;
  minTrust: Confidence;
  showResolved: boolean;
}

/**
 * Severity first, then how much the grade can be trusted — the order the TUI
 * panel draws — with resolved rows sunk below every open one so a fixed
 * finding never sits above work still to do.
 */
export function findingsPanelView(
  open: readonly FlatFinding[],
  resolved: readonly FlatFinding[],
  opts: FindingsPanelOpts,
): FindingsPanelView {
  const placed = open.filter(findingDrawable);
  const counts: Record<Severity, number> = { high: 0, med: 0, low: 0 };
  for (const f of placed) counts[f.severity]++;

  const bySeverity = (f: FlatFinding) => opts.severity === "all" || f.severity === opts.severity;
  const candidates = placed.filter(bySeverity);
  const visibleOpen = candidates.filter((f) => findingPassesTrust(f, opts.minTrust));
  const visibleResolved = opts.showResolved
    ? resolved.filter((f) => bySeverity(f) && findingPassesTrust(f, opts.minTrust))
    : [];

  const rows = [...visibleOpen, ...visibleResolved].sort(
    (a, b) =>
      Number(a.resolved) - Number(b.resolved) ||
      SEVERITY_ORDER[a.severity] - SEVERITY_ORDER[b.severity] ||
      TRUST_RANK[a.confidence] - TRUST_RANK[b.confidence] ||
      a.file.localeCompare(b.file) ||
      (a.line ?? 0) - (b.line ?? 0),
  );

  const apart = (f: FlatFinding) => f.pre_existing && !f.security_stage;

  return {
    rows,
    ownRows: rows.filter((f) => !apart(f)),
    preExistingRows: rows.filter(apart),
    counts,
    openCount: placed.length,
    fileCount: new Set(placed.map((f) => f.file)).size,
    resolvedCount: resolved.length,
    gatedCount: candidates.length - visibleOpen.length,
  };
}

export function toggleSeverity(current: SeverityFilter, clicked: Severity): SeverityFilter {
  return current === clicked ? "all" : clicked;
}

/** The row's right-hand tag: the category half of the engine's
 *  `producers · category` tag. The producers are already on the finding card;
 *  in a list the category is what tells two rows apart. */
export function findingLens(finding: Pick<FlatFinding, "raised_by" | "lens_category">): string {
  const tail = finding.lens_category.split("·").pop()?.trim();
  if (tail) return tail;
  return finding.raised_by[finding.raised_by.length - 1] ?? "";
}

export function clip(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, max - 2)}…` : text;
}

export function findingLocation(name: string, line: number | null, max = 24): string {
  const shown = clip(name, max);
  return line === null ? shown : `${shown}:${line}`;
}

export function arbiterSummary(counts: {
  arbiter_dropped: number;
  arbiter_merged: number;
  arbiter_regraded: number;
}): string | null {
  const parts = [
    counts.arbiter_dropped > 0 ? `${counts.arbiter_dropped} dropped` : "",
    counts.arbiter_merged > 0 ? `${counts.arbiter_merged} merged` : "",
    counts.arbiter_regraded > 0 ? `${counts.arbiter_regraded} regraded` : "",
  ].filter(Boolean);
  return parts.length > 0 ? `${parts.join(", ")} by arbiter` : null;
}

export function notPostedSummary(counts: { not_posted: number }): string | null {
  return counts.not_posted > 0 ? `${counts.not_posted} found and not posted` : null;
}

export function recurringSummary(counts: { recurring: number }): string | null {
  return counts.recurring > 0 ? `${counts.recurring} recurring` : null;
}

const ROUND_KIND_LABELS: Record<ReviewRoundLine["kind"], string> = {
  full: "full",
  changes_only: "changes only",
  full_by_hand: "full, by hand",
};

export function roundSummary(round: ReviewRoundLine | null | undefined): string | null {
  if (!round) return null;
  const parts = [
    `Round ${round.n}`,
    ROUND_KIND_LABELS[round.kind],
    round.passed ? "passed" : `${round.blocking_open} important open`,
  ];
  if (round.not_posted > 0) parts.push(`${round.not_posted} found and not posted`);
  return parts.join(" · ");
}

export interface StepBackView {
  title: string;
  body: string;
  patterns: string[];
  action: string;
}

export function stepBackView(card: StepBackCard): StepBackView {
  return {
    title: "Step back",
    body: `Review stopped after round ${card.after_round}: each of the last rounds left an Important finding open. Fix the pattern at its root, or review everything again.`,
    patterns: card.patterns,
    action: "Review everything again",
  };
}

export interface ReviewerScope {
  open: FlatFinding[];
  resolved: FlatFinding[];
  labels: string[];
}

/**
 * The findings one reviewer raised, under the same filter the diff applies
 * (`aiReviewFilter`), so the panel, its tab count and the collapsed rail never
 * count rows the diff is hiding.
 */
export function scopeToReviewer(
  ai: { findings: FlatFinding[]; resolved_findings?: FlatFinding[]; agent_summaries?: Record<string, string> } | null,
  filter: AgentFilter,
): ReviewerScope {
  const findings = ai?.findings ?? [];
  return {
    open: filterByAgent(findings, filter).filter(findingDrawable),
    resolved: filterByAgent(ai?.resolved_findings ?? [], filter),
    labels: uniqueAgentLabels(findings, Object.keys(ai?.agent_summaries ?? {})),
  };
}

/** A picker is worth showing when there is a choice, or a filter hiding rows.
 *  A lone reviewer's own filter hides nothing, so it gets no picker. */
export function showReviewerPicker(labels: readonly string[], filter: AgentFilter): boolean {
  if (labels.length > 1) return true;
  return filter !== ALL_REVIEWERS && !(labels.length === 1 && labels[0] === filter);
}
export function showEscalationDetails(finding: FlatFinding, expandedId: string | null): boolean {
  return finding.arbiter_verdict === "escalated" && finding.id === expandedId;
}

export function openFindingsTone(open: OpenFindingCounts): string {
  if (open.all_answered) return "text-add-fg";
  if (open.must_fix > 0) return "text-risk-med";
  return "text-fg-3";
}

export function openFindingsLabel(open: OpenFindingCounts): string {
  if (open.all_answered) return "✓ answered";
  let label = `${open.must_fix} open`;
  if (open.nits > 0) label += ` +${open.nits} ${open.nits === 1 ? "nit" : "nits"}`;
  if (open.pre_existing > 0) label += ` +${open.pre_existing} pre-existing`;
  return label;
}

export function detachedFindingsLine(detached: number): string | null {
  return detached > 0 ? `${detached} could not reattach` : null;
}

export function emptyFindingsStatus(detached: number): { text: string; tone: string } {
  if (detached === 0) return { text: EMPTY_FINDINGS_STATUS, tone: "text-add-fg" };
  return { text: `No placed findings; ${detached} could not reattach`, tone: "text-warning" };
}

// ADR 0177
import type { Ai, Confidence, FlatFinding } from "$lib/pageTypes";
import { findingAgentLabels } from "$lib/aiReviewAgents";
import { findingDrawable } from "$lib/diffAnnotations";
import { findingsPanelView, type FindingsPanelView } from "$lib/components/rpanel/findingsPanel";

export interface OverviewFindingsView extends FindingsPanelView {
  lenses: string[];
  reviewerCount: number;
  detachedCount: number;
}

export function overviewFindingsView(
  ai: Pick<Ai, "findings" | "resolved_findings"> | null,
  minTrust: Confidence,
): OverviewFindingsView {
  const all = ai?.findings ?? [];
  const open = all.filter(findingDrawable);
  const view = findingsPanelView(open, ai?.resolved_findings ?? [], {
    severity: "all",
    minTrust,
    showResolved: true,
  });
  const lenses = [...new Set(open.flatMap(findingAgentLabels))];
  const providers = new Set(open.flatMap((f) => f.providers.map((p) => p.trim()).filter(Boolean)));
  return { ...view, lenses, reviewerCount: providers.size, detachedCount: all.length - open.length };
}

export function lensCaption(lenses: readonly string[], reviewerCount: number): string {
  const parts = [...lenses];
  if (reviewerCount > 1) parts.push(`${reviewerCount} reviewers`);
  return parts.join(" · ");
}

export function confidenceWord(finding: Pick<FlatFinding, "resolved" | "confidence">): string {
  return finding.resolved ? "resolved" : finding.confidence;
}

// ADR 0004
export function canPromote(
  finding: Pick<FlatFinding, "resolved" | "promoted_to">,
  onPrView: boolean,
): boolean {
  return onPrView && !finding.resolved && finding.promoted_to == null;
}

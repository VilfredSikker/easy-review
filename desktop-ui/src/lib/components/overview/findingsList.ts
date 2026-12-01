import type { AiSnapshot, Confidence, FlatFinding, ThreadSnapshot } from "$lib/types";
import { findingAgentLabels } from "$lib/aiReviewAgents";
import { mergeFindingReplies } from "$lib/findingReplies";
import { findingsPanelView, type FindingsPanelView } from "$lib/components/rpanel/findingsPanel";

export interface OverviewFindingsView extends FindingsPanelView {
  lenses: string[];
  reviewerCount: number;
}

export function overviewFindingsView(
  ai: Pick<AiSnapshot, "findings" | "resolved_findings"> | null,
  minTrust: Confidence,
): OverviewFindingsView {
  const open = ai?.findings ?? [];
  const view = findingsPanelView(open, ai?.resolved_findings ?? [], {
    severity: "all",
    minTrust,
    showResolved: true,
  });
  const lenses = [...new Set(open.flatMap(findingAgentLabels))];
  const providers = new Set(open.flatMap((f) => f.providers.map((p) => p.trim()).filter(Boolean)));
  return { ...view, lenses, reviewerCount: providers.size };
}

export function lensCaption(lenses: readonly string[], reviewerCount: number): string {
  const parts = [...lenses];
  if (reviewerCount > 1) parts.push(`${reviewerCount} reviewers`);
  return parts.join(" · ");
}

export function confidenceWord(finding: Pick<FlatFinding, "resolved" | "confidence">): string {
  return finding.resolved ? "resolved" : finding.confidence;
}

export function canPromote(
  finding: Pick<FlatFinding, "resolved" | "promoted_to">,
  onPrView: boolean,
): boolean {
  return onPrView && !finding.resolved && finding.promoted_to == null;
}

export function promoteBody(finding: FlatFinding, thread: ThreadSnapshot | null): string {
  const parts = [finding.message_markdown ? `${finding.title}\n\n${finding.message_markdown}` : finding.title];
  for (const r of mergeFindingReplies(finding, thread)) {
    if (r.body_markdown === "…thinking") continue;
    const quoted = r.body_markdown
      .split("\n")
      .map((l) => `> ${l}`)
      .join("\n");
    parts.push(`> **${r.author}** replied:\n${quoted}`);
  }
  return parts.join("\n\n");
}

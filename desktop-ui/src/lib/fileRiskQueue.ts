import type { FileRiskSnapshot, FileSnapshot, MatchedRiskRule, RiskTier } from "$lib/types";
import { riskRows } from "$lib/components/rpanel/risksPanel";

export type RiskQueueSort = "risk" | "churn" | "status" | "findings" | "comments" | "path";

export type RiskQueueRow = {
  path: string;
  shown: RiskTier;
  tier: RiskTier;
  rule: MatchedRiskRule | null;
  aiReason: string | null;
  additions: number;
  deletions: number;
  churn: number;
  reviewed: boolean;
  status: FileSnapshot["status"];
  findingCount: number;
  commentCount: number;
};

const TIER_ORDER: Record<RiskTier, number> = { high: 0, med: 1, low: 2, ai: 3 };

const STATUS_ORDER: Record<FileSnapshot["status"], number> = {
  added: 0,
  deleted: 1,
  renamed: 2,
  copied: 3,
  unmerged: 4,
  modified: 5,
};

export function riskQueueRows(
  risks: FileRiskSnapshot[],
  files: FileSnapshot[],
  sort: RiskQueueSort,
): RiskQueueRow[] {
  const byPath = new Map(files.map((file) => [file.path, file]));
  const rows: RiskQueueRow[] = riskRows(files, risks).map((r) => {
    const file = byPath.get(r.path) as FileSnapshot;
    return {
      path: file.path,
      shown: r.shown,
      tier: r.tier,
      rule: r.rule,
      aiReason: r.aiReason,
      additions: file.additions,
      deletions: file.deletions,
      churn: file.additions + file.deletions,
      reviewed: file.reviewed,
      status: file.status,
      findingCount: file.finding_count ?? 0,
      commentCount: (file.comment_count ?? 0) + (file.question_count ?? 0),
    };
  });

  for (const risk of risks) {
    if (byPath.has(risk.path)) continue;
    rows.push({
      path: risk.path,
      shown: risk.risk,
      tier: "ai",
      rule: null,
      aiReason: risk.risk_reason || null,
      additions: 0,
      deletions: 0,
      churn: 0,
      reviewed: false,
      status: "modified",
      findingCount: 0,
      commentCount: 0,
    });
  }

  return rows.sort((a, b) => {
    const tieBreak = () => a.path.localeCompare(b.path);
    if (sort === "churn") return b.churn - a.churn || tieBreak();
    if (sort === "path") return tieBreak();
    if (sort === "status") return STATUS_ORDER[a.status] - STATUS_ORDER[b.status] || tieBreak();
    if (sort === "findings") return b.findingCount - a.findingCount || tieBreak();
    if (sort === "comments") return b.commentCount - a.commentCount || tieBreak();
    return TIER_ORDER[a.shown] - TIER_ORDER[b.shown] || tieBreak();
  });
}

export function riskCounts(rows: RiskQueueRow[]): Record<RiskTier, number> {
  const counts: Record<RiskTier, number> = { high: 0, med: 0, low: 0, ai: 0 };
  for (const row of rows) counts[row.shown] += 1;
  return counts;
}

export function ratedRows(rows: RiskQueueRow[]): RiskQueueRow[] {
  return rows.filter((row) => row.shown !== "ai");
}

export function riskWhy(row: RiskQueueRow): { text: string; source: "rule" | "ai" | null } {
  if (row.aiReason) return { text: row.aiReason, source: "ai" };
  if (row.rule && row.tier !== "ai") return { text: row.rule.label || row.rule.key, source: "rule" };
  return { text: "", source: null };
}

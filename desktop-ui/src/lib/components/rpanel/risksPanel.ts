import type { FileRiskSnapshot, MatchedRiskRule, RiskRuleSource, RiskTier } from "$lib/types";

export type { RiskRuleSource, RiskTier };

export interface RiskRuleWire {
  pattern: string;
  tier: string;
  readable: boolean;
  label: string | null;
  source: RiskRuleSource;
  fileCount: number;
}

export interface RiskSettingsWire {
  riskRules: RiskRuleWire[];
}

export interface RiskRow {
  path: string;
  tier: RiskTier;
  shown: RiskTier;
  rule: MatchedRiskRule | null;
  aiReason: string | null;
  reviewed: boolean;
}

export const TIER_ORDER: readonly RiskTier[] = ["high", "med", "low", "ai"];
const TIER_RANK: Record<RiskTier, number> = { high: 0, med: 1, low: 2, ai: 3 };

interface FileLike {
  path: string;
  reviewed: boolean;
  risk?: FileRiskSnapshot["risk"] | null;
  risk_tier?: RiskTier;
  risk_rule?: MatchedRiskRule | null;
}

export function riskRows(files: readonly FileLike[], aiRisks: readonly FileRiskSnapshot[]): RiskRow[] {
  const aiByPath = new Map(aiRisks.map((r) => [r.path, r]));
  const rows = files.map((file): RiskRow => {
    const tier = file.risk_tier ?? "ai";
    const ai = aiByPath.get(file.path);
    const aiRating = ai?.risk ?? file.risk ?? null;
    const aiSets = tier === "ai" && aiRating !== null;
    return {
      path: file.path,
      tier,
      shown: aiSets ? aiRating : tier,
      rule: file.risk_rule ?? null,
      aiReason: aiSets ? (ai?.risk_reason || null) : null,
      reviewed: file.reviewed,
    };
  });
  return rows.sort((a, b) => TIER_RANK[a.shown] - TIER_RANK[b.shown] || a.path.localeCompare(b.path));
}

export interface RiskGroup {
  tier: RiskTier;
  rows: RiskRow[];
}

export function groupRiskRows(rows: readonly RiskRow[]): RiskGroup[] {
  return TIER_ORDER.map((tier) => ({ tier, rows: rows.filter((r) => r.shown === tier) })).filter(
    (g) => g.rows.length > 0,
  );
}

export function tierCounts(rows: readonly RiskRow[]): Record<RiskTier, number> {
  const counts: Record<RiskTier, number> = { high: 0, med: 0, low: 0, ai: 0 };
  for (const r of rows) counts[r.shown]++;
  return counts;
}

export function unreviewedHigh(rows: readonly RiskRow[]): number {
  return rows.filter((r) => r.shown === "high" && !r.reviewed).length;
}

export function tierHeading(tier: RiskTier): string {
  return tier === "ai" ? "AI · not rated yet" : tier;
}

export function sourceLabel(source: RiskRuleSource): string {
  return source === "project" ? "project" : "yours";
}

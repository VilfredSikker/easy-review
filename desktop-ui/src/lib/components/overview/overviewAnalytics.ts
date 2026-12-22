import type { RepoAnalytics } from "$lib/types";

const DEPTH_LABELS: Record<string, string> = {
  quick: "Quick",
  standard: "Standard",
  deep: "Deep",
};

const FLOW_LABELS: Record<string, string> = {
  full: "Full",
  changes_only: "Changes only",
  full_by_hand: "Full by hand",
};

export function depthLabel(depth: string): string {
  return DEPTH_LABELS[depth] ?? depth;
}

export function flowLabel(kind: string): string {
  return FLOW_LABELS[kind] ?? kind;
}

export function formatDuration(ms: number): string {
  const totalSec = Math.round(ms / 1000);
  if (totalSec < 60) return `${totalSec}s`;
  const min = Math.floor(totalSec / 60);
  if (min < 60) return `${min}m`;
  const hr = Math.floor(min / 60);
  if (hr < 24) return `${hr}h`;
  return `${Math.floor(hr / 24)}d`;
}

export interface AnalyticsView {
  flows: { depth: string; kind: string; reviews: number }[];
  findings: { label: string; count: number }[];
  time: { median: string; p90: string; timed: number; notTimed: number };
  categories: { category: string; dismissed: number; decided: number }[];
  unreadable: number;
}

export function analyticsView(data: RepoAnalytics | null): AnalyticsView | null {
  if (data === null) return null;
  return {
    flows: data.reviews_by_flow.map((row) => ({
      depth: depthLabel(row.depth),
      kind: flowLabel(row.kind),
      reviews: row.reviews,
    })),
    findings: [
      { label: "Kept", count: data.findings.kept },
      { label: "Dismissed: wrong", count: data.findings.dismissed_wrong },
      { label: "Dismissed: intentional", count: data.findings.dismissed_intentional },
      { label: "Dismissed: does not matter", count: data.findings.dismissed_does_not_matter },
    ],
    time: {
      median: data.time_to_decide.median_ms === null ? "—" : formatDuration(data.time_to_decide.median_ms),
      p90: data.time_to_decide.p90_ms === null ? "—" : formatDuration(data.time_to_decide.p90_ms),
      timed: data.time_to_decide.timed,
      notTimed: data.time_to_decide.not_timed,
    },
    categories: data.dismissed_by_category.map((row) => ({
      category: row.category,
      dismissed: row.dismissed,
      decided: row.decided,
    })),
    unreadable: data.unreadable_buckets,
  };
}

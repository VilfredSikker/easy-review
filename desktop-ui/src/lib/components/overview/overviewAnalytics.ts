import type { RepoAnalytics } from "$lib/types";

const DEPTH_LABELS: Record<string, string> = {
  quick: "Quick",
  standard: "Standard",
  deep: "Deep",
};

const FLOW_LABELS: Record<string, string> = {
  default: "Default",
  deep: "Deep",
};

const DISMISSAL_LABELS: Record<string, string> = {
  wrong: "Wrong",
  intentional: "Intentional",
  does_not_matter: "Does not matter",
};

export function depthLabel(depth: string): string {
  return DEPTH_LABELS[depth] ?? depth;
}

export function flowLabel(flow: string): string {
  return FLOW_LABELS[flow] ?? flow;
}

export function share(part: number, whole: number): string {
  return whole === 0 ? "—" : `${Math.round((part / whole) * 100)}%`;
}

function duration(ms: number | null): string {
  return ms === null ? "—" : formatDuration(ms);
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
  flows: {
    flow: string;
    reviews: number;
    findings: number;
    kept: string;
    dismissed: string;
    timeToDecide: string;
    wallTime: string;
  }[];
  depths: { depth: string; reviews: number }[];
  kinds: { category: string; raised: number; kept: string; reason: string }[];
  findings: { label: string; count: number }[];
  time: { median: string; p90: string; timed: number; notTimed: number };
  categories: { category: string; dismissed: number; decided: number }[];
  unreadable: number;
}

export function analyticsView(data: RepoAnalytics | null): AnalyticsView | null {
  if (data === null) return null;
  return {
    flows: data.reviews_by_flow.map((row) => ({
      flow: flowLabel(row.flow),
      reviews: row.reviews,
      findings: row.findings,
      kept: share(row.kept, row.findings),
      dismissed: share(row.dismissed, row.findings),
      timeToDecide: duration(row.median_ms),
      wallTime: duration(row.wall_ms),
    })),
    depths: data.reviews_by_depth.map((row) => ({ depth: depthLabel(row.depth), reviews: row.reviews })),
    kinds: data.by_kind.map((row) => ({
      category: row.category,
      raised: row.raised,
      kept: share(row.kept, row.raised),
      reason:
        row.top_reason ??
        (row.top_dismissal === null ? "—" : (DISMISSAL_LABELS[row.top_dismissal] ?? row.top_dismissal)),
    })),
    findings: [
      { label: "Kept", count: data.findings.kept },
      { label: "Dismissed: wrong", count: data.findings.dismissed_wrong },
      { label: "Dismissed: intentional", count: data.findings.dismissed_intentional },
      { label: "Dismissed: does not matter", count: data.findings.dismissed_does_not_matter },
    ],
    time: {
      median: duration(data.time_to_decide.median_ms),
      p90: duration(data.time_to_decide.p90_ms),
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

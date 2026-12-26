import type { AnalyticsView } from "$lib/components/overview/overviewAnalytics";

type Cell = string | number;

function cell(value: Cell): string {
  const text = String(value);
  const safe = /^[=+\-@\t\r]/.test(text) ? `'${text}` : text;
  return /[",\r\n]/.test(safe) ? `"${safe.replaceAll('"', '""')}"` : safe;
}

function section(title: string, header: string[], rows: Cell[][]): string {
  return [[title], header, ...rows].map((row) => row.map(cell).join(",")).join("\r\n");
}

export function analyticsCsv(view: AnalyticsView, { repo, days }: { repo: string; days: string }): string {
  const sections = [
    section("Repo analytics", ["Repository", "Range in days"], [[repo, days]]),
    section(
      "By flow",
      ["Flow", "Reviews", "Findings", "Kept", "Dismissed", "Time to decide", "Wall time"],
      view.flows.map((r) => [r.flow, r.reviews, r.findings, r.kept, r.dismissed, r.timeToDecide, r.wallTime]),
    ),
    section(
      "By kind of finding",
      ["Kind of finding", "Raised", "Kept", "Top dismissal reason"],
      view.kinds.map((r) => [r.category, r.raised, r.kept, r.reason]),
    ),
    section(
      "By part",
      ["Part", "PRs", "Findings", "Kept", "Dismissed"],
      view.parts.map((r) => [r.label, r.prs, r.findings, r.kept, r.dismissed]),
    ),
    section("Is memory helping?", ["Measure", "Value"], view.memory.map((r) => [r.measure, r.value])),
    section("How findings ended", ["Decision", "Count"], view.findings.map((r) => [r.label, r.count])),
    section("Reviews by depth", ["Depth", "Reviews"], view.depths.map((r) => [r.depth, r.reviews])),
    section(
      "Most often dismissed",
      ["Category", "Dismissed", "Decided"],
      view.categories.map((r) => [r.category, r.dismissed, r.decided]),
    ),
  ];
  return `${sections.join("\r\n\r\n")}\r\n`;
}

export function csvFileName(repo: string, days: string): string {
  return `${repo.replace(/[^A-Za-z0-9._-]+/g, "-")}-analytics-${days}d.csv`;
}

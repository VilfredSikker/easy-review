import { isTabRoute, replacesEntry, type AppRoute, type TabRoute } from "$lib/nav/routes";
import type { TabKey } from "$lib/protocol/generated/TabKey";

export type OverviewSection = "branch" | "triage" | "diagrams";

const SECTIONS: readonly OverviewSection[] = ["branch", "triage", "diagrams"];

export function overviewSectionId(section: OverviewSection): string {
  return `ov-${section}`;
}

export function overviewSectionOf(param: string | undefined): OverviewSection | null {
  return SECTIONS.find((section) => section === param) ?? null;
}

export type SectionStep = { go: TabRoute; replace: boolean } | "shown" | null;

export function overviewSectionStep(
  current: AppRoute | null,
  section: OverviewSection,
  activeTab: TabKey | null,
): SectionStep {
  const tab = current && isTabRoute(current) ? current.tab : activeTab;
  if (tab === null) return null;
  if (current?.to === "overview" && current.tab === tab && current.section === section) return "shown";
  const go: TabRoute = { to: "overview", tab, section };
  return { go, replace: replacesEntry(current, go) };
}

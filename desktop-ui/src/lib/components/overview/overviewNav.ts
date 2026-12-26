import { tick } from "svelte";
import type { Navigator } from "$lib/nav/navigator";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import { shownReviewPage } from "$lib/nav/entryPoints";
import { rightRail } from "$lib/stores/rightRail.svelte";
import { rightPanelTab } from "$lib/stores/rightPanelTab.svelte";
import { overviewSectionInAside } from "./overviewModel";
import { overviewCollapse } from "$lib/stores/overviewCollapse.svelte";
import { overviewSectionId, overviewSectionStep, type OverviewSection } from "./overviewSection";

export type { OverviewSection };

const FOLD: Partial<Record<OverviewSection, string>> = {
  branch: "aside-branch",
  diagrams: "diagrams",
};

export async function showOverviewSection(
  nav: Navigator,
  section: OverviewSection,
  activeTab: () => TabKey | null = () => null,
): Promise<void> {
  const fold = FOLD[section];
  if (overviewSectionInAside(section)) rightRail.expand();
  if (fold) overviewCollapse.open(fold);
  const step = overviewSectionStep(nav.current, section, activeTab());
  if (step === "shown") await scrollToOverviewSection(section);
  else if (step) await nav.go(step.go, { replace: step.replace });
}

export async function scrollToOverviewSection(section: OverviewSection): Promise<void> {
  await tick();
  document.getElementById(overviewSectionId(section))?.scrollIntoView({ block: "start", behavior: "smooth" });
}

export function showDiagrams(nav: Navigator, activeTab: () => TabKey | null): void {
  const page = shownReviewPage(nav.current);
  if (page === "tour" || page === "diff") {
    rightPanelTab.set("diagrams");
    rightRail.expand();
    return;
  }
  void showOverviewSection(nav, "diagrams", activeTab);
}

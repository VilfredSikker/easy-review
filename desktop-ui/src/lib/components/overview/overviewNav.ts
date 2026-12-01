import { tick } from "svelte";
import { reviewPage } from "$lib/stores/reviewPage.svelte";
import { rightRail } from "$lib/stores/rightRail.svelte";
import { rightPanelTab } from "$lib/stores/rightPanelTab.svelte";
import { overviewCollapse } from "$lib/stores/overviewCollapse.svelte";

export type OverviewSection = "branch" | "triage" | "diagrams";

export function overviewSectionId(section: OverviewSection): string {
  return `ov-${section}`;
}

const FOLD: Partial<Record<OverviewSection, string>> = {
  branch: "aside-branch",
  diagrams: "diagrams",
};

export async function showOverviewSection(section: OverviewSection): Promise<void> {
  reviewPage.show("overview");
  if (reviewPage.current !== "overview") return;
  const fold = FOLD[section];
  if (fold) overviewCollapse.open(fold);
  await tick();
  const el = document.getElementById(overviewSectionId(section));
  if (!el) return;
  el.scrollIntoView({ block: "start", behavior: "smooth" });
}

export function showDiagrams(): void {
  const page = reviewPage.current;
  if (page === "tour" || page === "diff") {
    rightPanelTab.set("diagrams");
    rightRail.expand();
    return;
  }
  void showOverviewSection("diagrams");
}

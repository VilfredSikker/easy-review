export type PrimaryRightPanelTab = "findings" | "risks" | "comments" | "diagrams";
export type SecondaryRightPanelTab = "branch" | "triage";
export type RightPanelTab = PrimaryRightPanelTab | SecondaryRightPanelTab;

export const PRIMARY_TABS: readonly PrimaryRightPanelTab[] = ["findings", "risks", "comments", "diagrams"];
export const SECONDARY_TABS: readonly SecondaryRightPanelTab[] = ["branch", "triage"];

export const SECONDARY_TAB_LABELS: Record<SecondaryRightPanelTab, string> = {
  branch: "Branch & PR",
  triage: "Triage & checklist",
};

export const RIGHT_PANEL_TAB_KEY = "er.rightPanel.tab";

const ALL_TABS: readonly string[] = [...PRIMARY_TABS, ...SECONDARY_TABS];

export function isSecondaryTab(tab: RightPanelTab): tab is SecondaryRightPanelTab {
  return (SECONDARY_TABS as readonly string[]).includes(tab);
}

export function parseRightPanelTab(raw: string | null | undefined): RightPanelTab {
  if (raw && ALL_TABS.includes(raw)) return raw as RightPanelTab;
  return "findings";
}

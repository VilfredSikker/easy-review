export type PrimaryRightPanelTab = "findings" | "risks" | "comments" | "diagrams";
export type SecondaryRightPanelTab = "branch" | "triage";
export type RightPanelTab = PrimaryRightPanelTab | SecondaryRightPanelTab;

export type LegacyRightPanelTab = "review" | "notes" | "context";

export const PRIMARY_TABS: readonly PrimaryRightPanelTab[] = ["findings", "risks", "comments", "diagrams"];
export const SECONDARY_TABS: readonly SecondaryRightPanelTab[] = ["branch", "triage"];

export const SECONDARY_TAB_LABELS: Record<SecondaryRightPanelTab, string> = {
  branch: "Branch & PR",
  triage: "Triage & checklist",
};

export const RIGHT_PANEL_TAB_KEY = "er.rightPanel.tab";
export const LEGACY_RIGHT_PANEL_TAB_KEY = "rightPanelActiveTab";

const ALL_TABS: readonly string[] = [...PRIMARY_TABS, ...SECONDARY_TABS];

export function isSecondaryTab(tab: RightPanelTab): tab is SecondaryRightPanelTab {
  return (SECONDARY_TABS as readonly string[]).includes(tab);
}

export function migrateRightPanelTab(raw: string | null | undefined): RightPanelTab {
  if (raw === "review") return "findings";
  if (raw === "notes") return "comments";
  if (raw === "context") return "diagrams";
  if (raw && ALL_TABS.includes(raw)) return raw as RightPanelTab;
  return "findings";
}

export function migrateLegacyStoredTab(raw: string | null | undefined): RightPanelTab {
  if (raw === "branch") return "findings";
  return migrateRightPanelTab(raw);
}

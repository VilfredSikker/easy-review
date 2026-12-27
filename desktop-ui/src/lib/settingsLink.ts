import type { SettingsTab } from "./pageTypes";

export type SettingsSectionId = "risk-rules" | "concurrency" | "uninstall" | "display";

export interface SettingsTarget {
  tab: SettingsTab;
  section: SettingsSectionId | null;
}

const SECTION_TAB: Record<SettingsSectionId, SettingsTab> = {
  "risk-rules": "review",
  concurrency: "ai",
  uninstall: "general",
  display: "general",
};

const TABS: readonly SettingsTab[] = ["general", "ai", "review", "projects", "terminal"];

export function isSettingsSection(to: string): to is SettingsSectionId {
  return Object.hasOwn(SECTION_TAB, to);
}

export function resolveSettingsTarget(to: string | null | undefined): SettingsTarget | null {
  if (!to) return null;
  if (isSettingsSection(to)) return { tab: SECTION_TAB[to], section: to };
  return isSettingsTab(to) ? { tab: to, section: null } : null;
}

function isSettingsTab(to: string): to is SettingsTab {
  return (TABS as readonly string[]).includes(to);
}

export function settingsSectionDomId(section: SettingsSectionId): string {
  return `settings-${section}`;
}

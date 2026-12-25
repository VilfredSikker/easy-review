import { remoteParts } from "./prOpen";

export type RepoHomeTabId =
  | "overview"
  | "architecture"
  | "knowledge"
  | "memory"
  | "analytics"
  | "activity"
  | "setup";

export interface RepoHomeTabInfo {
  id: RepoHomeTabId;
  label: string;
  needsRemote: boolean;
}

export const REPO_HOME_TAB_INFO: readonly RepoHomeTabInfo[] = [
  { id: "overview", label: "Overview", needsRemote: true },
  { id: "architecture", label: "Architecture", needsRemote: false },
  { id: "knowledge", label: "Knowledge", needsRemote: true },
  { id: "memory", label: "Memory", needsRemote: true },
  { id: "analytics", label: "Analytics", needsRemote: true },
  { id: "activity", label: "Activity", needsRemote: true },
  { id: "setup", label: "Setup", needsRemote: false },
];

export function hasRemote(project: { remote?: string | null }): boolean {
  return remoteParts(project) !== null;
}

export function repoHomeTitle(project: { name: string; remote?: string | null }): string {
  const parts = remoteParts(project);
  return parts ? `${parts.owner}/${parts.repo}` : project.name;
}

export function availableTabs<T extends Pick<RepoHomeTabInfo, "needsRemote">>(
  tabs: readonly T[],
  project: { remote?: string | null },
): T[] {
  const remote = hasRemote(project);
  return tabs.filter((tab) => remote || !tab.needsRemote);
}

export function shownTab(wanted: RepoHomeTabId, project: { remote?: string | null }): RepoHomeTabId {
  const tabs = availableTabs(REPO_HOME_TAB_INFO, project);
  return tabs.some((tab) => tab.id === wanted) ? wanted : tabs[0].id;
}

export function headLine(head: { branch: string | null; sha: string | null } | null): string {
  if (!head) return "";
  return [head.branch, head.sha?.slice(0, 7)].filter(Boolean).join(" · ");
}

import type { Component } from "svelte";
import type { ProjectView } from "$lib/pageTypes";
import { availableTabs, REPO_HOME_TAB_INFO, type RepoHomeTabInfo } from "$lib/repoHomeModel";

export interface RepoHomeTabProps {
  project: ProjectView;
}

export interface RepoHomeBadge {
  text: string;
  tone: "error" | "warning" | "accent";
}

export interface RepoHomeTabEntry {
  component?: Component<RepoHomeTabProps>;
  badge?: (project: ProjectView) => RepoHomeBadge | null;
}

export type RepoHomeTab = RepoHomeTabInfo & RepoHomeTabEntry;

const REGISTERED: Partial<Record<RepoHomeTabInfo["id"], RepoHomeTabEntry>> = {};

export function repoHomeTabs(project: ProjectView): RepoHomeTab[] {
  return availableTabs(REPO_HOME_TAB_INFO, project).map((info) => ({ ...info, ...REGISTERED[info.id] }));
}

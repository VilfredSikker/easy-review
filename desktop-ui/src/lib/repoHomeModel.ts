import type { RepoPage } from "$lib/nav/routes";
import { remoteParts } from "./prOpen";

export interface RepoPageInfo {
  id: RepoPage;
  label: string;
  needsRemote: boolean;
}

export interface RepoHomeBadge {
  text: string;
  tone: "error" | "warning" | "accent";
}

export const REPO_PAGES: readonly RepoPageInfo[] = [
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

export function availablePages(project: { remote?: string | null }): RepoPageInfo[] {
  const remote = hasRemote(project);
  return REPO_PAGES.filter((page) => remote || !page.needsRemote);
}

export function shownPage(wanted: RepoPage, project: { remote?: string | null }): RepoPage {
  const pages = availablePages(project);
  return pages.some((page) => page.id === wanted) ? wanted : pages[0].id;
}

export function pageLabel(page: RepoPage): string {
  return REPO_PAGES.find((info) => info.id === page)?.label ?? page;
}

export function headLine(head: { branch: string | null; sha: string | null } | null): string {
  if (!head) return "";
  return [head.branch, head.sha?.slice(0, 7)].filter(Boolean).join(" · ");
}

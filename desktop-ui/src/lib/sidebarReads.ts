import type { PageView, ProjectView, TabSummary, WorktreeRecord } from "./pageTypes";

export type DetectView = Pick<PageView, "tabs" | "active_tab" | "branch" | "detected_pr_number">;

export interface SidebarReads {
  projects(snapshot: Pick<PageView, "projects">): ProjectView[];
  worktrees(snapshot: Pick<PageView, "worktrees">): WorktreeRecord[];
  detectedPrNumber(snapshot: DetectView, tab: TabSummary | undefined): number | null;
  projectsLoaded?(): boolean;
}

const fromSnapshot: SidebarReads = {
  projects: (snapshot) => snapshot.projects ?? [],
  worktrees: (snapshot) => snapshot.worktrees ?? [],
  detectedPrNumber: (snapshot) => snapshot.detected_pr_number ?? null,
};

let reads: SidebarReads = fromSnapshot;

export function readSidebarFrom(next: SidebarReads): void {
  reads = next;
}

export function sidebarProjects(snapshot: Pick<PageView, "projects"> | null | undefined): ProjectView[] {
  return snapshot ? reads.projects(snapshot) : [];
}

export function sidebarProjectsLoaded(): boolean {
  return reads.projectsLoaded?.() ?? true;
}

export function sidebarWorktrees(snapshot: Pick<PageView, "worktrees"> | null | undefined): WorktreeRecord[] {
  return snapshot ? reads.worktrees(snapshot) : [];
}

export function detectedPrNumber(snapshot: DetectView): number | null {
  const tab = snapshot.tabs.find((t) => t.is_active) ?? snapshot.tabs[snapshot.active_tab];
  return reads.detectedPrNumber(snapshot, tab);
}

import type { PageView, TabSummary } from "./pageTypes";
import { sourceOfView } from "./diffSource";

export type ViewParts = {
  active_tab: number;
  repo_root: string;
  pr_number: number | null;
  branch: string;
  mode: string;
};

function activeTab(view: Pick<PageView, "tabs" | "active_tab">): TabSummary | undefined {
  return (
    view.tabs?.find((t) => t.is_active) ??
    (typeof view.active_tab === "number" ? view.tabs?.[view.active_tab] : undefined)
  );
}

export function viewParts(view: PageView): ViewParts {
  const tab = activeTab(view);
  return {
    active_tab: view.active_tab,
    repo_root: tab?.repo_root ?? "",
    pr_number: tab?.pr_number ?? null,
    branch: tab?.branch ?? "",
    mode: view.mode ?? "",
  };
}

export function viewIdentity(view: PageView): string {
  const p = viewParts(view);
  return `${p.active_tab}|${p.repo_root}|${p.pr_number ?? ""}|${p.branch}|${p.mode}`;
}

function panelMode(view: PageView): string {
  return view.mode ? sourceOfView(view) : "";
}

export function rightPanelIdentity(view: PageView): string {
  const p = viewParts(view);
  return `${p.active_tab}|${p.repo_root}|${p.pr_number ?? ""}|${p.branch}|${panelMode(view)}`;
}

export function tabViewKey(view: Pick<PageView, "tabs" | "active_tab">): string {
  const tab = activeTab(view);
  if (!tab) return `idx:${view.active_tab}`;
  const branch = tab.pr_number != null ? "" : (tab.branch ?? "");
  return `${tab.idx}|${tab.repo_root}|${tab.kind}|${branch}|${tab.pr_number ?? ""}`;
}

export type TaskTarget = {
  repo_root: string;
  pr_number: number | null;
  remote_repo: string | null;
  branch_label: string;
};

export function viewTaskTarget(view: PageView): TaskTarget | null {
  const tab = view.tabs?.find((t) => t.is_active);
  if (!tab) return null;
  return {
    repo_root: tab.repo_root,
    pr_number: tab.pr_number,
    remote_repo: tab.kind === "remote_pr" ? tab.remote : null,
    branch_label: tab.live_branch ?? tab.branch ?? view.branch,
  };
}

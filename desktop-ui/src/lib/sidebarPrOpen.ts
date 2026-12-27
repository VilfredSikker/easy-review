import { remoteParts, type TabOpenRequest } from "./prOpen";
import { longAge } from "./relativeTime";
import type { PrInfo, ProjectView, TabSummary } from "./pageTypes";

const PR_ICON_PATH = "M6 3v12M18 9a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM6 21a3 3 0 1 0 0-6 3 3 0 0 0 0 6zM18 9a9 9 0 0 1-9 9";

export function findPrTab(
  project: Pick<ProjectView, "root_path" | "remote">,
  prNumber: number,
  tabs: readonly TabSummary[],
): TabSummary | null {
  const parts = remoteParts(project);
  const slug = parts ? `${parts.owner}/${parts.repo}`.toLowerCase() : "";
  return (
    tabs.find((t) => {
      if (t.pr_number !== prNumber) return false;
      if (slug && t.remote) return t.remote.toLowerCase() === slug;
      return t.repo_root === project.root_path;
    }) ?? null
  );
}

export function isPrShownInTab(
  project: Pick<ProjectView, "root_path" | "remote" | "is_active">,
  pr: Pick<PrInfo, "number" | "head_ref">,
  tab: TabSummary | null | undefined,
): boolean {
  if (!tab) return false;
  if (findPrTab(project, pr.number, [tab])) return true;
  if (tab.kind === "remote_pr") return tab.pr_number === pr.number && project.is_active;
  return (
    tab.kind === "local_branch" &&
    tab.branch === pr.head_ref &&
    tab.repo_root === project.root_path
  );
}

export function sidebarPrOpenRequest(
  project: Pick<ProjectView, "id" | "name">,
  pr: Pick<PrInfo, "number" | "title" | "author" | "updated_at" | "state" | "is_draft">,
  now: number = Date.now(),
): TabOpenRequest {
  let state = "Pull request";
  if (pr.state === "MERGED") state = "Merged pull request";
  else if (pr.is_draft) state = "Draft pull request";
  const age = pr.updated_at ? longAge(pr.updated_at, now) : "";
  const context = [state, pr.author, age ? `updated ${age}` : ""].filter(Boolean).join(" · ");
  return {
    key: `${project.id}:${pr.number}`,
    title: pr.title,
    ref: `${project.name} #${pr.number}`,
    context,
    iconPath: PR_ICON_PATH,
    tone: pr.state === "MERGED" ? "periwinkle" : "add-fg",
    quote: null,
  };
}

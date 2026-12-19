import { describe, expect, test } from "bun:test";
import { findPrTab, isPrShownInTab, sidebarPrOpenRequest } from "./sidebarPrOpen";
import type { TabSummary } from "./pageTypes";

const tab = (over: Partial<TabSummary>): TabSummary => ({
  idx: 0,
  label: "tab",
  kind: "local_branch",
  branch: null,
  pr_number: null,
  remote: null,
  repo_root: "/work/app",
  is_active: false,
  change_token: "",
  ...over,
});

const project = { root_path: "/work/app", remote: "https://github.com/acme/app.git" };

describe("findPrTab", () => {
  test("matches a tab on the same remote and PR number", () => {
    const tabs = [tab({ idx: 0, pr_number: 7, remote: "acme/other" }), tab({ idx: 1, pr_number: 7, remote: "Acme/App" })];
    expect(findPrTab(project, 7, tabs)?.idx).toBe(1);
  });

  test("falls back to the clone when the tab names no remote", () => {
    const tabs = [tab({ idx: 2, pr_number: 7, repo_root: "/work/app" })];
    expect(findPrTab(project, 7, tabs)?.idx).toBe(2);
    expect(findPrTab({ ...project, root_path: "/elsewhere" }, 7, tabs)).toBeNull();
  });

  test("a different PR in the same repo is not a match", () => {
    expect(findPrTab(project, 8, [tab({ pr_number: 7, remote: "acme/app" })])).toBeNull();
  });
});

describe("isPrShownInTab", () => {
  const shown = { ...project, is_active: true };
  const pr = { number: 2107, head_ref: "dev-516-atlas-rights" };

  test("a tab on the PR's checkout branch is the PR, whatever the branch is called", () => {
    const checkout = tab({ branch: "pr/2107", pr_number: 2107, remote: "acme/app" });
    expect(isPrShownInTab(shown, pr, checkout)).toBe(true);
  });

  test("a tab on the PR's head branch is the PR before its number is known", () => {
    expect(isPrShownInTab(shown, pr, tab({ branch: "dev-516-atlas-rights" }))).toBe(true);
  });

  test("a remote PR tab is the PR in the active project", () => {
    const remote = tab({ kind: "remote_pr", pr_number: 2107, repo_root: "/elsewhere" });
    expect(isPrShownInTab(shown, pr, remote)).toBe(true);
    expect(isPrShownInTab({ ...shown, is_active: false }, pr, remote)).toBe(false);
  });

  test("another PR, another repo and no tab are not the PR", () => {
    expect(isPrShownInTab(shown, pr, tab({ branch: "pr/2110", pr_number: 2110, remote: "acme/app" }))).toBe(false);
    expect(isPrShownInTab(shown, pr, tab({ branch: "pr/2107", pr_number: 2107, remote: "acme/other" }))).toBe(false);
    expect(isPrShownInTab(shown, pr, null)).toBe(false);
  });
});

describe("sidebarPrOpenRequest", () => {
  const now = Date.parse("2026-10-30T12:00:00Z");
  const pr = {
    number: 42,
    title: "Reorder migrations",
    author: "sul",
    updated_at: "2026-10-30T11:39:00Z",
    state: "OPEN" as const,
    is_draft: false,
  };

  test("names the PR, its repo and when it last moved", () => {
    const req = sidebarPrOpenRequest({ id: "p1", name: "app" }, pr, now);
    expect(req).toMatchObject({
      key: "p1:42",
      title: "Reorder migrations",
      ref: "app #42",
      context: "Pull request · sul · updated 21 min ago",
      tone: "add-fg",
      quote: null,
    });
  });

  test("says when the PR is a draft or merged", () => {
    expect(sidebarPrOpenRequest({ id: "p", name: "app" }, { ...pr, is_draft: true }, now).context).toStartWith(
      "Draft pull request",
    );
    const merged = sidebarPrOpenRequest({ id: "p", name: "app" }, { ...pr, state: "MERGED", updated_at: "" }, now);
    expect(merged.context).toBe("Merged pull request · sul");
    expect(merged.tone).toBe("periwinkle");
  });
});

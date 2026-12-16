import { describe, expect, it } from "bun:test";
import type { PageView, TabSummary } from "./pageTypes";
import { rightPanelIdentity, viewIdentity, viewTaskTarget } from "./viewIdentity";

function tab(over: Partial<TabSummary>): TabSummary {
  return {
    idx: 0,
    label: "repo",
    kind: "working",
    branch: null,
    pr_number: null,
    remote: null,
    repo_root: "/r/repo",
    is_active: true,
    change_token: "",
    ...over,
  };
}

function view(row: TabSummary, branch = ""): PageView {
  return { tabs: [row], branch } as unknown as PageView;
}

describe("viewTaskTarget", () => {
  it("takes a Working tab's branch from its row before diff(tab) has loaded", () => {
    const target = viewTaskTarget(view(tab({ live_branch: "feature" })));
    expect(target?.branch_label).toBe("feature");
  });

  it("falls back to the view's branch while the row has none", () => {
    expect(viewTaskTarget(view(tab({}), "main"))?.branch_label).toBe("main");
  });

  it("files a local PR under its clone, and a remote PR under its owner/repo, as the task host does", () => {
    const localPr = tab({ kind: "local_branch", pr_number: 7, remote: "acme/b", live_branch: "pr/7" });
    expect(viewTaskTarget(view(localPr))?.remote_repo).toBeNull();
    const remotePr = tab({ kind: "remote_pr", pr_number: 9, remote: "acme/g", repo_root: "" });
    expect(viewTaskTarget(view(remotePr))?.remote_repo).toBe("acme/g");
  });
});

describe("rightPanelIdentity", () => {
  function modeView(mode: string, scope: "pr" | "branch" | "" = "branch"): PageView {
    return {
      tabs: [tab({ branch: "feature" })],
      active_tab: 0,
      mode,
      tour: { scope },
    } as unknown as PageView;
  }

  it("keeps the panel across Tour and the branch diff the tour returns to", () => {
    expect(rightPanelIdentity(modeView("tour", "branch"))).toBe(rightPanelIdentity(modeView("branch")));
  });

  it("keeps the panel across a PR tour and the PR diff", () => {
    expect(rightPanelIdentity(modeView("tour", "pr"))).toBe(rightPanelIdentity(modeView("pr")));
  });

  it("still remounts on a mode change Tour does not return to", () => {
    expect(rightPanelIdentity(modeView("tour", "branch"))).not.toBe(rightPanelIdentity(modeView("unstaged")));
    expect(rightPanelIdentity(modeView("branch"))).not.toBe(rightPanelIdentity(modeView("staged")));
    expect(rightPanelIdentity(modeView("tour", "pr"))).not.toBe(rightPanelIdentity(modeView("branch")));
  });

  it("matches the view identity outside Tour", () => {
    for (const mode of ["branch", "unstaged", "staged", "history", "pr"]) {
      expect(rightPanelIdentity(modeView(mode))).toBe(viewIdentity(modeView(mode)));
    }
  });

  it("remounts on a tab change", () => {
    const other = { ...modeView("branch"), tabs: [tab({ branch: "other" })] } as PageView;
    expect(rightPanelIdentity(other)).not.toBe(rightPanelIdentity(modeView("branch")));
  });
});

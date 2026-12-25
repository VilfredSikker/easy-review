import { describe, expect, it } from "bun:test";
import { availableTabs, headLine, REPO_HOME_TAB_INFO, repoHomeTitle, shownTab } from "./repoHomeModel";

const ledger = { name: "ledger", remote: "northwind/ledger" };
const scratch = { name: "scratch", remote: null };

describe("repo home tabs", () => {
  it("offers all seven for a project with a remote", () => {
    expect(availableTabs(REPO_HOME_TAB_INFO, ledger).map((tab) => tab.label)).toEqual([
      "Overview",
      "Architecture",
      "Knowledge",
      "Memory",
      "Analytics",
      "Activity",
      "Setup",
    ]);
  });

  it("offers only Architecture and Setup without a remote", () => {
    expect(availableTabs(REPO_HOME_TAB_INFO, scratch).map((tab) => tab.id)).toEqual(["architecture", "setup"]);
  });

  it("falls back to the first offered tab", () => {
    expect(shownTab("memory", ledger)).toBe("memory");
    expect(shownTab("memory", scratch)).toBe("architecture");
    expect(shownTab("setup", scratch)).toBe("setup");
  });
});

describe("repo home header", () => {
  it("names the remote, or the project without one", () => {
    expect(repoHomeTitle(ledger)).toBe("northwind/ledger");
    expect(repoHomeTitle({ name: "ledger", remote: "https://github.com/northwind/ledger.git" })).toBe("northwind/ledger");
    expect(repoHomeTitle(scratch)).toBe("scratch");
  });

  it("shows the branch and short sha it has", () => {
    expect(headLine({ branch: "main", sha: "4f2c9a1d8e" })).toBe("main · 4f2c9a1");
    expect(headLine({ branch: null, sha: null })).toBe("");
    expect(headLine(null)).toBe("");
  });
});

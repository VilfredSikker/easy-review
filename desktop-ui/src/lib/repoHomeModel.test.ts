import { describe, expect, it } from "bun:test";
import { availablePages, headLine, pageLabel, repoHomeTitle, shownPage } from "./repoHomeModel";

const ledger = { name: "ledger", remote: "northwind/ledger" };
const scratch = { name: "scratch", remote: null };

describe("repo home pages", () => {
  it("offers all seven for a project with a remote", () => {
    expect(availablePages(ledger).map((page) => page.label)).toEqual([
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
    expect(availablePages(scratch).map((page) => page.id)).toEqual(["architecture", "setup"]);
  });

  it("falls back to the first offered page", () => {
    expect(shownPage("memory", ledger)).toBe("memory");
    expect(shownPage("memory", scratch)).toBe("architecture");
    expect(shownPage("setup", scratch)).toBe("setup");
  });

  it("labels a page", () => {
    expect(pageLabel("activity")).toBe("Activity");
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

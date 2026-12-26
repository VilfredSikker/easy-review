import { describe, expect, it } from "bun:test";
import type { RepoRoute } from "$lib/nav/routes";
import type { Project } from "$lib/protocol/generated/Project";
import { repoLinks } from "./repoLinks";

const project = (id: string, remote: string | null, rootPath = `/src/${id}`): Project => ({
  id,
  name: id,
  rootPath,
  remote,
  remoteOnly: false,
  autoTriageMaxDiffKb: 0,
  reviewIgnoreGlobs: [],
});

const projects = [project("scratch", null), project("ledger", "northwind/ledger"), project("ledger-copy", "northwind/ledger")];
const href = (route: RepoRoute) => `/repo/${route.project}/${route.page}`;

describe("repoLinks", () => {
  it("links the analytics and memory pages of the tab's repository", () => {
    expect(repoLinks(projects, { remote: "northwind/ledger", repo_root: "/elsewhere" }, href)).toEqual({
      analytics: "/repo/ledger/analytics",
      memory: "/repo/ledger/memory",
    });
  });

  it("prefers the project at the tab's checkout", () => {
    const links = repoLinks(projects, { remote: "northwind/ledger", repo_root: "/src/ledger-copy" }, href);
    expect(links?.memory).toBe("/repo/ledger-copy/memory");
  });

  it("answers nothing without a remote or a listed project", () => {
    expect(repoLinks(projects, undefined, href)).toBeNull();
    expect(repoLinks(projects, { remote: null, repo_root: "/src/scratch" }, href)).toBeNull();
    expect(repoLinks(projects, { remote: "northwind/other", repo_root: "/src/other" }, href)).toBeNull();
  });
});

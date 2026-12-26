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

  it("matches the remote whatever its spelling", () => {
    const registered = [project("ledger", "Northwind/Ledger")];
    for (const remote of ["northwind/ledger", "git@github.com:northwind/ledger.git", "https://github.com/NORTHWIND/Ledger/"]) {
      expect(repoLinks(registered, { remote, repo_root: "/elsewhere" }, href)?.memory).toBe("/repo/ledger/memory");
    }
  });

  it("links a remote-only project by its remote, never by its root", () => {
    const remoteOnly = [{ ...project("hosted", "northwind/ledger", ""), remoteOnly: true }];
    expect(repoLinks(remoteOnly, { remote: "Northwind/Ledger", repo_root: "" }, href)?.memory).toBe("/repo/hosted/memory");
    expect(repoLinks(remoteOnly, { remote: null, repo_root: "" }, href)).toBeNull();
  });

  it("links the project at the tab's checkout when the tab names no remote", () => {
    expect(repoLinks(projects, { remote: null, repo_root: "/src/scratch" }, href)?.memory).toBe("/repo/scratch/memory");
  });

  it("answers nothing without a tab or a listed project", () => {
    expect(repoLinks(projects, undefined, href)).toBeNull();
    expect(repoLinks(projects, { remote: null, repo_root: "/src/other" }, href)).toBeNull();
    expect(repoLinks(projects, { remote: "northwind/other", repo_root: "/src/other" }, href)).toBeNull();
  });
});

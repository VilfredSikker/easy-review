import { describe, expect, it } from "bun:test";
import type { Project } from "$lib/protocol/generated/Project";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import { RepoHomeData } from "./repoHomeData";

const project = (id: string, over: Partial<Project> = {}): Project => ({
  id,
  name: id,
  rootPath: `/work/northwind/${id}`,
  remote: null,
  remoteOnly: false,
  autoTriageMaxDiffKb: 0,
  reviewIgnoreGlobs: [],
  ...over,
});

function fake(values: Resource[]) {
  const reads: ResourceKey[] = [];
  const resources = {
    read(key: ResourceKey) {
      reads.push(key);
      const value = values.find((held) => held.kind === key.kind);
      return value ? { key, version: 1, value } : undefined;
    },
  };
  return { reads, backend: { resources } };
}

const projects: Resource = {
  kind: "projects",
  projects: [project("ledger", { remote: "northwind/ledger" }), project("scratch"), project("mirror", { remote: "northwind/mirror", remoteOnly: true })],
};

describe("RepoHomeData", () => {
  it("finds the project the URL names and offers its pages", () => {
    const { backend } = fake([projects]);
    const home = new RepoHomeData(backend, () => "scratch");
    expect(home.project?.name).toBe("scratch");
    expect(home.pages.map((page) => page.id)).toEqual(["architecture", "setup"]);
    expect(home.missing).toBe(false);
  });

  it("follows the getter when the project changes", () => {
    const { backend } = fake([projects]);
    let id = "ledger";
    const home = new RepoHomeData(backend, () => id);
    expect(home.root).toBe("/work/northwind/ledger");
    id = "scratch";
    expect(home.root).toBe("/work/northwind/scratch");
  });

  it("reads the head and setup keyed by the project's root, with no active tab", () => {
    const { backend, reads } = fake([
      projects,
      { kind: "repo_head", root: "/work/northwind/ledger", branch: "main", sha: "4f2c9a1d8e" },
    ]);
    const home = new RepoHomeData(backend, () => "ledger");
    expect(home.head?.branch).toBe("main");
    expect(home.setup).toBeNull();
    expect(reads).toContainEqual({ kind: "repo_head", root: "/work/northwind/ledger" });
    expect(reads).toContainEqual({ kind: "repo_setup", root: "/work/northwind/ledger" });
  });

  it("reads nothing by root for a remote-only project", () => {
    const { backend, reads } = fake([projects]);
    const home = new RepoHomeData(backend, () => "mirror");
    expect(home.root).toBe("");
    expect(home.head).toBeNull();
    expect(home.setup).toBeNull();
    expect(reads.every((key) => key.kind === "projects")).toBe(true);
  });

  it("tells a removed project from projects still loading", () => {
    expect(new RepoHomeData(fake([]).backend, () => "ledger").missing).toBe(false);
    expect(new RepoHomeData(fake([projects]).backend, () => "gone").missing).toBe(true);
  });
});

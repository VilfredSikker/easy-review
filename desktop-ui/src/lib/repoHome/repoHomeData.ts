import { createContext } from "svelte";
import type { Project } from "$lib/protocol/generated/Project";
import type { RepoHead } from "$lib/protocol/generated/RepoHead";
import type { RepoSetup } from "$lib/protocol/generated/RepoSetup";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { repoSetupKey } from "$lib/repoSetup";
import { RunHistory } from "$lib/repoHome/runHistory";
import { availablePages, type RepoPageInfo } from "$lib/repoHomeModel";

export interface RepoHomeReads {
  readonly resources: { read(key: ResourceKey): Versioned<Resource> | undefined };
}

export class RepoHomeData {
  readonly runs = new RunHistory();

  constructor(
    private readonly backend: RepoHomeReads,
    private readonly projectId: () => string | undefined,
  ) {}

  get projects(): Project[] | null {
    const held = this.backend.resources.read({ kind: "projects" })?.value;
    return held?.kind === "projects" ? held.projects : null;
  }

  get project(): Project | null {
    const id = this.projectId();
    return this.projects?.find((project) => project.id === id) ?? null;
  }

  get missing(): boolean {
    const projects = this.projects;
    return projects !== null && !projects.some((project) => project.id === this.projectId());
  }

  get root(): string {
    const project = this.project;
    return project && !project.remoteOnly ? project.rootPath : "";
  }

  get pages(): RepoPageInfo[] {
    const project = this.project;
    return project ? availablePages(project) : [];
  }

  get head(): RepoHead | null {
    const root = this.root;
    const held = root ? this.backend.resources.read({ kind: "repo_head", root })?.value : undefined;
    return held?.kind === "repo_head" ? held : null;
  }

  get setup(): RepoSetup | null {
    const root = this.root;
    const held = root ? this.backend.resources.read(repoSetupKey(root))?.value : undefined;
    return held?.kind === "repo_setup" ? held : null;
  }
}

export const [getRepoHome, setRepoHome] = createContext<RepoHomeData>();

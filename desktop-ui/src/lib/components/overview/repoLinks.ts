import type { RepoRoute } from "$lib/nav/routes";
import type { Project } from "$lib/protocol/generated/Project";
import type { TabRow } from "$lib/protocol/generated/TabRow";
import { remoteKey } from "$lib/stores/projectsAdapter";

export interface RepoLinks {
  analytics: string;
  memory: string;
}

export function repoLinks(
  projects: readonly Project[],
  row: Pick<TabRow, "remote" | "repo_root"> | undefined,
  href: (route: RepoRoute) => string,
): RepoLinks | null {
  if (!row) return null;
  const remote = remoteKey(row.remote);
  const project =
    projects.find((candidate) => !candidate.remoteOnly && candidate.rootPath === row.repo_root) ??
    (remote === null ? undefined : projects.find((candidate) => remoteKey(candidate.remote) === remote));
  if (!project) return null;
  const to = (page: "analytics" | "memory") => href({ to: "repo", project: project.id, page });
  return { analytics: to("analytics"), memory: to("memory") };
}

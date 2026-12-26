import type { RepoRoute } from "$lib/nav/routes";
import type { Project } from "$lib/protocol/generated/Project";
import type { TabRow } from "$lib/protocol/generated/TabRow";

export interface RepoLinks {
  analytics: string;
  memory: string;
}

export function repoLinks(
  projects: readonly Project[],
  row: Pick<TabRow, "remote" | "repo_root"> | undefined,
  href: (route: RepoRoute) => string,
): RepoLinks | null {
  if (!row?.remote) return null;
  const sameRemote = projects.filter((project) => project.remote === row.remote);
  const project = sameRemote.find((candidate) => candidate.rootPath === row.repo_root) ?? sameRemote[0];
  if (!project) return null;
  const to = (page: "analytics" | "memory") => href({ to: "repo", project: project.id, page });
  return { analytics: to("analytics"), memory: to("memory") };
}

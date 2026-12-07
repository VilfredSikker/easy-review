import type { ResourceClient } from "$lib/protocol/client";
import type { Branch } from "$lib/protocol/generated/Branch";
import type { Branches } from "$lib/protocol/generated/Branches";
import type { Command } from "$lib/protocol/generated/Command";
import type { ErError } from "$lib/protocol/generated/ErError";
import type { Project } from "$lib/protocol/generated/Project";
import type { ProjectReviewSettingsPatch } from "$lib/protocol/generated/ProjectReviewSettingsPatch";
import type { Prs } from "$lib/protocol/generated/Prs";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { BranchInfo, ProjectView, TabSummary } from "$lib/pageTypes";
import { prCacheAge, projectPrFields, prsKey } from "./prsAdapter";
import { profileLogRateLimited } from "$lib/profileLog";
import { resourceKeyId, type ResourceStore } from "./resourceStore";

export const PROJECTS_KEY: ResourceKey = { kind: "projects" };

export type ReviewSettingsChange = Partial<ProjectReviewSettingsPatch>;

export function branchesKey(project: string): ResourceKey {
  return { kind: "branches", project };
}

export function remoteKey(remote: string | null | undefined): string | null {
  const trimmed = remote?.trim().replace(/\.git$/i, "").replace(/\/+$/, "");
  if (!trimmed) return null;
  const url = /github\.com[:/]+([^/]+)\/([^/]+)$/i.exec(trimmed);
  return (url ? `${url[1]}/${url[2]}` : trimmed).toLowerCase();
}

export function isActiveProject(project: Project, active: TabSummary | null): boolean {
  if (!active) return false;
  if (!project.remoteOnly) return project.rootPath === active.repo_root;
  const remote = remoteKey(active.remote);
  return remote !== null && remote === remoteKey(project.remote);
}

export function branchRows(
  branches: Branches,
  active: TabSummary | null,
  isActive: boolean,
): { local: BranchInfo[]; auto: BranchInfo[] } {
  const current = (isActive ? active?.branch : null) ?? branches.currentBranch;
  const row = (branch: Branch): BranchInfo => ({
    name: branch.name,
    upstream: branch.upstream,
    is_current: branch.name === current,
    is_merged: branch.isMerged,
    worktree_path: branch.worktreePath,
    pr_number: branch.prNumber,
  });
  return { local: branches.localBranches.map(row), auto: branches.autoBranches.map(row) };
}

function projectRow(
  project: Project,
  held: Branches | undefined,
  prs: Prs | undefined,
  active: TabSummary | null,
  nowMs: number,
): ProjectView {
  const isActive = isActiveProject(project, active);
  const { local, auto } = held ? branchRows(held, active, isActive) : { local: [], auto: [] };
  const row = { id: project.id, remote: project.remote, remote_only: project.remoteOnly };
  return {
    id: project.id,
    name: project.name,
    root_path: project.rootPath,
    remote: project.remote,
    remote_only: project.remoteOnly,
    is_active: isActive,
    local_branches: local,
    auto_branches: auto,
    ...projectPrFields(row, prs, nowMs),
    auto_triage_max_diff_kb: project.autoTriageMaxDiffKb,
    review_ignore_globs: project.reviewIgnoreGlobs,
  };
}

export function projectsFromResource(
  wire: readonly Project[],
  branches: (project: string) => Branches | undefined,
  prs: (remote: string) => Prs | undefined,
  active: TabSummary | null,
  nowMs: number,
): ProjectView[] {
  return wire.map((project) =>
    projectRow(project, branches(project.id), project.remote ? prs(project.remote) : undefined, active, nowMs),
  );
}

interface ProjectMemo {
  held: Branches | undefined;
  prs: Prs | undefined;
  isActive: boolean;
  activeBranch: string | null;
  view: ProjectView;
}

function ageUnseen(view: ProjectView, age: { pr_cache_stale: boolean; pr_cache_age_ms: number | null }): boolean {
  if (age.pr_cache_stale !== view.pr_cache_stale) return false;
  return !age.pr_cache_stale || age.pr_cache_age_ms === view.pr_cache_age_ms;
}

export class ProjectRows {
  private readonly memo = new WeakMap<Project, ProjectMemo>();
  private last: ProjectView[] = [];

  read(
    wire: readonly Project[],
    branches: (project: string) => Branches | undefined,
    prs: (remote: string) => Prs | undefined,
    active: TabSummary | null,
    nowMs: number,
  ): ProjectView[] {
    const next = wire.map((project) => this.row(project, branches(project.id), project.remote ? prs(project.remote) : undefined, active, nowMs));
    const same = next.length === this.last.length && next.every((view, i) => view === this.last[i]);
    if (!same) this.last = next;
    return this.last;
  }

  get current(): ProjectView[] {
    return this.last;
  }

  private row(project: Project, held: Branches | undefined, prs: Prs | undefined, active: TabSummary | null, nowMs: number): ProjectView {
    const isActive = isActiveProject(project, active);
    const activeBranch = isActive ? (active?.branch ?? null) : null;
    const memo = this.memo.get(project);
    if (memo && memo.held === held && memo.prs === prs && memo.isActive === isActive && memo.activeBranch === activeBranch) {
      const age = prs ? prCacheAge(memo.view, prs.fetchedAtMs, nowMs) : null;
      if (!age || ageUnseen(memo.view, age)) return memo.view;
      memo.view = { ...memo.view, ...age };
      return memo.view;
    }
    const view = projectRow(project, held, prs, active, nowMs);
    this.memo.set(project, { held, prs, isActive, activeBranch, view });
    return view;
  }
}

const ACK_FETCH_WAIT_MS = 2_000;

interface ProjectsAdapterDeps {
  store: Pick<ResourceStore, "get" | "show" | "send">;
  client: Pick<ResourceClient, "fetch">;
  activeTab: () => TabSummary | null;
  report: (command: string, e: ErError) => void;
  now?: () => number;
  profile?: (command: string, ms: number) => void;
  sleep?: (ms: number) => Promise<void>;
}

export class ProjectsAdapter {
  private readonly branchHolds = new Map<string, () => void>();
  private readonly prHolds = new Map<string, () => void>();

  constructor(private readonly deps: ProjectsAdapterDeps) {
    deps.store.show(PROJECTS_KEY);
  }

  private readonly rows = new ProjectRows();

  get projects(): ProjectView[] {
    const held = this.deps.store.get(PROJECTS_KEY)?.value;
    if (held?.kind !== "projects") return [];
    const branches = (project: string) => {
      const value = this.deps.store.get(branchesKey(project))?.value;
      return value?.kind === "branches" ? value : undefined;
    };
    const now = (this.deps.now ?? Date.now)();
    const started = performance.now();
    const before = this.rows.current;
    const projects = this.rows.read(held.projects, branches, (remote) => this.prs(remote), this.deps.activeTab(), now);
    if (projects !== before) {
      profileLogRateLimited("projects_derive", { ms: Math.round((performance.now() - started) * 100) / 100, projects: projects.length }, 4);
    }
    return projects;
  }

  get loaded(): boolean {
    return this.deps.store.get(PROJECTS_KEY)?.value?.kind === "projects";
  }

  get projectIds(): string[] {
    const held = this.deps.store.get(PROJECTS_KEY)?.value;
    return held?.kind === "projects" ? held.projects.map((p) => p.id) : [];
  }

  get remotes(): string[] {
    const held = this.deps.store.get(PROJECTS_KEY)?.value;
    if (held?.kind !== "projects") return [];
    return [...new Set(held.projects.flatMap((p) => (p.remote ? [p.remote] : [])))];
  }

  get heldPrs(): Prs[] {
    return this.remotes.flatMap((remote) => {
      const value = this.prs(remote);
      return value ? [value] : [];
    });
  }

  showPrs(remotes: readonly string[]): void {
    showExactly(this.prHolds, remotes, (remote) => this.deps.store.show(prsKey(remote)));
  }

  showBranches(ids: readonly string[]): void {
    showExactly(this.branchHolds, ids, (id) => this.deps.store.show(branchesKey(id)));
  }

  reorder(orderedIds: string[]): Promise<void> {
    return this.write("reorder_projects", { kind: "reorder_projects", ordered: orderedIds });
  }

  deleteProject(projectId: string): Promise<void> {
    return this.write("delete_project", { kind: "delete_project", project: projectId });
  }

  addTrackedBranch(projectId: string, name: string): Promise<void> {
    return this.write(
      "add_tracked_branch",
      { kind: "add_tracked_branch", project: projectId, name },
    );
  }

  removeTrackedBranch(projectId: string, name: string): Promise<void> {
    return this.write(
      "remove_tracked_branch",
      { kind: "remove_tracked_branch", project: projectId, name },
    );
  }

  patchReviewSettings(projectId: string, change: ReviewSettingsChange): Promise<void> {
    const patch: ProjectReviewSettingsPatch = {
      autoTriageMaxDiffKb: null,
      reviewIgnoreGlobAdd: null,
      reviewIgnoreGlobRemove: null,
      ...change,
    };
    return this.write(
      "patch_project_review_settings",
      { kind: "patch_project_review_settings", project: projectId, patch },
    );
  }

  refreshPrList(): Promise<void> {
    return this.write("refresh_pr_list", { kind: "refresh_pr_list" });
  }

  refreshProjectPrList(projectId: string): Promise<void> {
    return this.write("refresh_project_pr_list", { kind: "refresh_project_pr_list", project: projectId });
  }

  /** Nothing paints: the server keeps the 50-pin cap, and the `prs` push shows it. */
  savePr(projectId: string, prNumber: number, title: string): Promise<void> {
    return this.write(
      "save_pr",
      { kind: "save_pr", project: projectId, number: prNumber, title },
    );
  }

  unsavePr(projectId: string, prNumber: number): Promise<void> {
    return this.write("unsave_pr", { kind: "unsave_pr", project: projectId, number: prNumber });
  }

  /** As `savePr`: the server's dismissed filter shows in the `prs` push. */
  dismissPr(projectId: string, prNumber: number): Promise<void> {
    return this.write(
      "dismiss_remote_pr",
      { kind: "dismiss_pr", project: projectId, number: prNumber },
    );
  }

  undismissPr(projectId: string, prNumber: number): Promise<void> {
    return this.write(
      "undismiss_remote_pr",
      { kind: "undismiss_pr", project: projectId, number: prNumber },
    );
  }

  /** Local branches neither checked out nor tracked; read once, never shown. */
  async availableBranches(projectId: string): Promise<string[]> {
    const [entry] = await this.deps.client.fetch([{ kind: "available_branches", project: projectId }]);
    return entry?.value.kind === "available_branches" ? entry.value.branches : [];
  }

  /**
   * Sends `command`; it resolves once each resource the `Ack` names is held
   * at that version, so the caller's pending paint gives way to the new rows
   * and not to the old ones.
   */
  private async write(name: string, command: Command): Promise<void> {
    const started = performance.now();
    let ack;
    try {
      ack = await this.deps.store.send(command);
    } catch (e) {
      this.deps.report(name, e as ErError);
      return;
    }
    const sleep = this.deps.sleep ?? ((ms: number) => new Promise<void>((r) => setTimeout(r, ms)));
    const due = ack.changed.filter(({ key }) => this.isShown(key));
    const deadline = Date.now() + ACK_FETCH_WAIT_MS;
    while (due.some(({ key, version }) => (this.deps.store.get(key)?.version ?? -1) < version)) {
      if (Date.now() > deadline) return;
      await sleep(16);
    }
    this.deps.profile?.(name, performance.now() - started);
  }

  private prs(remote: string): Prs | undefined {
    const value = this.deps.store.get(prsKey(remote))?.value;
    return value?.kind === "prs" ? value : undefined;
  }

  private isShown(key: ResourceKey): boolean {
    if (resourceKeyId(key) === resourceKeyId(PROJECTS_KEY)) return true;
    if (key.kind === "prs") return this.prHolds.has(key.remote);
    return key.kind === "branches" && this.branchHolds.has(key.project);
  }
}

function showExactly(holds: Map<string, () => void>, wanted: readonly string[], show: (id: string) => () => void): void {
  const keep = new Set(wanted);
  for (const [id, release] of holds) {
    if (keep.has(id)) continue;
    release();
    holds.delete(id);
  }
  for (const id of keep) {
    if (!holds.has(id)) holds.set(id, show(id));
  }
}

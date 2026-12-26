import type { Ack } from "$lib/protocol/generated/Ack";
import type { Command } from "$lib/protocol/generated/Command";
import type { Project } from "$lib/protocol/generated/Project";
import type { RepoFindingRow } from "$lib/protocol/generated/RepoFindingRow";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabRow } from "$lib/protocol/generated/TabRow";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import type { MemoryProposalAction } from "$lib/protocol/generated/MemoryProposalAction";
import type { AppRoute } from "$lib/nav/routes";
import { remoteParts } from "$lib/prOpen";

export interface OverviewActionsDeps {
  resources: {
    send(command: Command): Promise<Ack>;
    whenAt(key: ResourceKey, version: number): Promise<void>;
    get(key: ResourceKey): Versioned<Resource> | undefined;
  };
  project: () => Project | null;
  go: (route: AppRoute) => Promise<unknown> | unknown;
}

interface Target {
  file?: string;
  matches: (tab: TabRow) => boolean;
}

export class OverviewActions {
  constructor(private readonly deps: OverviewActionsDeps) {}

  async decide(action: MemoryProposalAction): Promise<void> {
    const remote = this.deps.project()?.remote;
    if (remote) await this.settled({ kind: "memory_proposal", remote, action });
  }

  async refresh(docId: string): Promise<void> {
    const project = this.deps.project();
    if (!project?.remote || project.remoteOnly) return;
    await this.settled({ kind: "refresh_knowledge", remote: project.remote, root: project.rootPath, docIds: [docId] });
  }

  async openPr(number: number, file?: string): Promise<void> {
    const project = this.deps.project();
    const parts = project && remoteParts(project);
    if (!project || !parts) return;
    const command: Command = project.remoteOnly
      ? { kind: "open_remote_pr", ...parts, number, replace: false }
      : { kind: "open_pr_review", projectId: project.id, prNumber: number, replace: false };
    await this.open(command, { file, matches: (tab) => tab.pr_number === number });
  }

  async openFinding(row: RepoFindingRow): Promise<void> {
    if (row.pr !== null) return this.openPr(row.pr, row.file);
    const project = this.deps.project();
    const branch = row.branch;
    if (!project || project.remoteOnly || branch === null) return;
    await this.open(
      { kind: "open_project_branch", projectId: project.id, branch, replace: false },
      { file: row.file, matches: (tab) => tab.branch === branch },
    );
  }

  private async open(command: Command, target: Target): Promise<void> {
    await this.settled(command);
    const held = this.deps.resources.get({ kind: "tabs" })?.value;
    if (held?.kind !== "tabs") return;
    const tab = held.tabs.find((row) => row.key === held.active);
    if (!tab || !target.matches(tab)) return;
    await this.deps.go({
      to: target.file ? "diff" : "overview",
      tab: tab.key,
      ...(target.file ? { file: target.file } : {}),
    });
  }

  private async settled(command: Command): Promise<void> {
    const ack = await this.deps.resources.send(command);
    await Promise.all(ack.changed.map(({ key, version }) => this.deps.resources.whenAt(key, version)));
  }
}

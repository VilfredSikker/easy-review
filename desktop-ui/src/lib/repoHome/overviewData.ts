import { analyticsView } from "$lib/components/overview/overviewAnalytics";
import type { Project } from "$lib/protocol/generated/Project";
import type { RepoSetup } from "$lib/protocol/generated/RepoSetup";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import { remoteParts } from "$lib/prOpen";
import type { RepoHomeReads } from "./repoHomeData";
import type { RunHistory } from "./runHistory";
import {
  activityLines,
  analyticsCard,
  findingsCard,
  knowledgeCard,
  memoryCard,
  prCard,
  runRows,
  type OverviewView,
} from "./overviewModel";

export const ANALYTICS_WINDOW_DAYS = 30;

export interface OverviewSource {
  readonly project: Project | null;
  readonly root: string;
  readonly setup: RepoSetup | null;
  readonly runs: RunHistory;
}

export class OverviewData {
  constructor(
    private readonly backend: RepoHomeReads,
    private readonly source: OverviewSource,
    private readonly now: () => number = Date.now,
  ) {}

  private held<K extends Resource["kind"]>(key: ResourceKey, kind: K): Extract<Resource, { kind: K }> | null {
    const value = this.backend.resources.read(key)?.value;
    return value?.kind === kind ? (value as Extract<Resource, { kind: K }>) : null;
  }

  get view(): OverviewView | null {
    const project = this.source.project;
    const remote = project?.remote ?? "";
    if (!project || !remoteParts(project)) return null;
    const root = this.source.root;
    const now = this.now();

    const knowledge = this.held({ kind: "knowledge", remote, root }, "knowledge");
    const memory = this.held({ kind: "memory", remote }, "memory");
    const analytics = this.held({ kind: "analytics", remote, window_days: ANALYTICS_WINDOW_DAYS }, "analytics");
    const activity = this.held({ kind: "activity", remote }, "activity");
    const jobs = this.held({ kind: "jobs" }, "jobs");
    const findings = this.held({ kind: "repo_findings", remote }, "repo_findings");
    const prs = this.held({ kind: "prs", remote }, "prs");
    const setup = this.source.setup;

    return {
      neverSetUp: setup?.status === "never_set_up",
      local: root !== "",
      knowledge: knowledge ? knowledgeCard(knowledge) : null,
      memory: memory ? memoryCard(memory, analytics?.memory_helping ?? null) : null,
      analytics: analytics ? analyticsCard(analyticsView(analytics)) : null,
      changes: activity ? activityLines(activity, knowledge?.docs ?? [], now) : null,
      runs: jobs ? runRows(this.source.runs.collect(jobs.tasks), { remote, root }) : null,
      findings: findings ? findingsCard(findings) : null,
      prs: prs ? prCard(prs, project.id) : null,
    };
  }
}

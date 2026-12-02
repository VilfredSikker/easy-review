import type { ArenaScope, ReviewerRef } from "$lib/types/arena";

export type LauncherReviewerMode = "models" | "agents";

export interface AgentGroupConfig {
  agent_kind: string;
  models: ReviewerRef[];
  title?: string;
}

export interface ArenaStartConfig {
  title?: string;
  agent_kind?: string;
  mode?: LauncherReviewerMode;
  reviewers?: ReviewerRef[];
  agent_groups?: AgentGroupConfig[];
  scope: ArenaScope;
  rounds?: number;
  arbiter?: ReviewerRef;
  files?: string[];
  confirm?: boolean;
  effort?: string;
}

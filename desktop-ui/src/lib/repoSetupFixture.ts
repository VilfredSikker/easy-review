import type { RepoSetup } from "$lib/protocol/generated/RepoSetup";
import type { RepoSetupPlan } from "$lib/protocol/generated/RepoSetupPlan";
import type { RepoSetupSummary } from "$lib/protocol/generated/RepoSetupSummary";

export function plan(over: Partial<RepoSetupPlan> = {}): RepoSetupPlan {
  return {
    repo: "acme/widgets",
    defaultBranch: "main",
    commit: "0123456789ab",
    agentCalls: 2,
    githubCalls: 0,
    instructionFiles: ["CLAUDE.md", "docs/adr/0001-why.md"],
    leftOut: [],
    added: [],
    changed: [],
    removed: [],
    unchanged: false,
    ...over,
  };
}

export function setup(over: Partial<RepoSetup> = {}): RepoSetup {
  return {
    root: "/r",
    status: "never_set_up",
    reason: null,
    detail: null,
    offer: true,
    plan: plan(),
    taskId: null,
    summary: null,
    lastRun: null,
    instructions: [],
    settings: null,
    ...over,
  };
}

export const summary: RepoSetupSummary = {
  languages: ["Rust"],
  frameworks: [],
  buildCommands: ["cargo build"],
  testCommands: ["cargo test"],
  instructionFiles: ["CLAUDE.md"],
  memory: [{ file: "CLAUDE.md", ruleKey: "no-comments", text: "Flag new comments.", enabled: true }],
  rulesKey: "widgets",
  riskDefault: "ai",
  riskRules: [{ pattern: "docs/**", tier: "low", label: "Docs" }],
};

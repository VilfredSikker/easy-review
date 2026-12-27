import type { RepoSetup } from "$lib/protocol/generated/RepoSetup";
import type { RepoSetupPlan } from "$lib/protocol/generated/RepoSetupPlan";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";

export function repoSetupKey(root: string): ResourceKey {
  return { kind: "repo_setup", root };
}

function count(n: number, one: string, many = `${one}s`): string {
  return `${n} ${n === 1 ? one : many}`;
}

export function agentCalls(plan: RepoSetupPlan): string {
  return count(plan.agentCalls, "agent call");
}

export function githubReads(plan: RepoSetupPlan): string | null {
  return plan.githubCalls > 0 ? `GitHub reads: about ${plan.githubCalls}` : null;
}

export function readsLine(plan: RepoSetupPlan): string {
  return `${count(plan.instructionFiles.length, "instruction file")} at ${plan.defaultBranch}@${plan.commit}`;
}

export interface ChangedFile {
  mark: "+" | "~" | "−";
  path: string;
  tone: "text-add-fg" | "text-warning" | "text-del-fg";
}

export function changedFiles(plan: RepoSetupPlan): ChangedFile[] {
  return [
    ...plan.added.map((path) => ({ mark: "+" as const, path, tone: "text-add-fg" as const })),
    ...plan.changed.map((path) => ({ mark: "~" as const, path, tone: "text-warning" as const })),
    ...plan.removed.map((path) => ({ mark: "−" as const, path, tone: "text-del-fg" as const })),
  ];
}

export function setupRowDescription(setup: RepoSetup | null): string {
  if (!setup) return "Open a local repository to set it up";
  const plan = setup.plan;
  switch (setup.status) {
    case "checking":
      return "Checking this repository…";
    case "unavailable":
      return setup.reason ? `Not available: ${setup.reason}` : "Not available for this repository";
    case "never_set_up":
      return plan ? `Not set up · ${agentCalls(plan)} to read ${readsLine(plan)}` : "Not set up";
    case "stale":
      return plan
        ? `${count(changedFiles(plan).length, "instruction file")} changed on ${plan.defaultBranch} · ${agentCalls(plan)}`
        : "Instruction files changed";
    case "current":
      if (!plan) return "Set up";
      return plan.unchanged
        ? `Set up from ${plan.defaultBranch}@${plan.commit}`
        : `Set up · ${agentCalls(plan)} to restore what is missing`;
    case "running":
      return "Running…";
    case "done":
      return "Finished — review what it wrote";
    case "failed":
      return `Failed: ${setup.reason ?? "see the task log"}`;
  }
}

export function canStart(setup: RepoSetup | null): boolean {
  if (!setup?.plan) return false;
  return setup.status !== "running" && setup.status !== "checking" && setup.status !== "unavailable";
}

export type SetupPane = "offer" | "progress" | "summary" | "failed" | "waiting";

export function setupPane(setup: RepoSetup | null): SetupPane {
  switch (setup?.status) {
    case "never_set_up":
    case "stale":
      return "offer";
    case "running":
      return "progress";
    case "done":
      return setup.summary ? "summary" : "waiting";
    case "current":
      return setup.summary ? "summary" : "offer";
    case "failed":
      return "failed";
    default:
      return "waiting";
  }
}

export function progressLines(log: readonly { source: string; text: string }[], keep = 8): string[] {
  return log
    .filter((line) => line.source === "status")
    .map((line) => line.text)
    .slice(-keep);
}

export function setupTitle(pane: SetupPane, setup: RepoSetup | null): string {
  if (pane === "summary") return "Repo setup result";
  if (setup?.status === "stale") return "Instruction files changed";
  return "Set up this repository";
}

export type SetupFocus = "later" | "accept" | "hide";

export function focusTarget(pane: SetupPane): SetupFocus {
  if (pane === "summary") return "accept";
  if (pane === "progress") return "hide";
  return "later";
}

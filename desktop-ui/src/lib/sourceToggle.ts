import { diffSourceOf } from "./diffSource";
import type { PageView } from "./pageTypes";

export interface SourceToggleState {
  localAvailable: boolean;
  prAvailable: boolean;
  localReason: string | null;
  prReason: string | null;
}

export function sourceToggleState(input: {
  prNumber: number | null | undefined;
  tabKind: string | undefined;
  localBranchCheckedOut: boolean | undefined;
}): SourceToggleState {
  const prAvailable = input.prNumber != null;
  const remote = input.tabKind === "remote_pr";
  const prOnlyBranch =
    input.tabKind === "local_branch" && prAvailable && input.localBranchCheckedOut !== true;
  let localReason: string | null = null;
  if (remote) localReason = "Remote PR: no local checkout";
  else if (prOnlyBranch) localReason = "Branch is not checked out: same diff as PR Diff";
  return {
    localAvailable: localReason === null,
    prAvailable,
    localReason,
    prReason: prAvailable ? null : "No PR for this branch",
  };
}

export type DiffSource = "local" | "pr";

export function activeDiffSource(
  mode: string | undefined,
  tourScope: string | undefined,
): DiffSource {
  return diffSourceOf(mode as PageView["mode"] | undefined, tourScope) === "pr" ? "pr" : "local";
}

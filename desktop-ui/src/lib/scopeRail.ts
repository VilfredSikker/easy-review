import type { PageView, CommitSummary } from "./pageTypes";
import { diffSourceOf } from "./diffSource";

export type DiffModeName = PageView["mode"];
export type LocalScope = "branch" | "unstaged" | "staged";

export interface LocalScopeInputs {
  remote: boolean;
  readOnly: boolean;
  features: { viewBranch: boolean; viewUnstaged: boolean; viewStaged: boolean };
}

export function localScopes({ remote, readOnly, features }: LocalScopeInputs): LocalScope[] {
  if (remote) return [];
  const scopes: LocalScope[] = [];
  if (features.viewBranch) scopes.push("branch");
  if (features.viewUnstaged && !readOnly) scopes.push("unstaged");
  if (features.viewStaged && !readOnly) scopes.push("staged");
  return scopes;
}

export function pressedScope(mode: DiffModeName): LocalScope | null {
  const source = diffSourceOf(mode, undefined);
  switch (source) {
    case "unstaged":
    case "staged":
      return source;
    case "branch":
    case "history":
      return "branch";
    default:
      return null;
  }
}

export function viewIsPr(
  mode: DiffModeName,
  tourScope: string | undefined,
  remote: boolean,
  lastSourceWasPr: boolean,
): boolean {
  const source = diffSourceOf(mode, tourScope);
  if (remote || source === "pr") return true;
  if (source === "history") return lastSourceWasPr;
  return false;
}

export function footerScopeLabel(
  mode: DiffModeName,
  isPr: boolean,
  selectedSha: string | null,
): string {
  switch (mode) {
    case "history":
      return selectedSha ? `Commit ${selectedSha.slice(0, 7)}` : "Commit";
    case "unstaged":
      return "Unstaged";
    case "staged":
      return "Staged";
    case "conflicts":
      return "Conflicts";
    case "hidden":
      return "Hidden";
    default:
      return isPr ? "PR Diff" : "Local branch";
  }
}

export function commitDiffstat(
  c: Pick<CommitSummary, "additions" | "deletions">,
): { additions: number; deletions: number } | null {
  if (c.additions == null || c.deletions == null) return null;
  return { additions: c.additions, deletions: c.deletions };
}

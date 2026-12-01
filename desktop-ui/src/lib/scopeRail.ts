import type { AppSnapshot, CommitSummary } from "./types";

export type DiffModeName = AppSnapshot["mode"];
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
  switch (mode) {
    case "unstaged":
    case "staged":
      return mode;
    case "branch":
    case "history":
    case "tour":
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
  if (remote || mode === "pr") return true;
  if (mode === "tour") return tourScope === "pr";
  if (mode === "history") return lastSourceWasPr;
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
    case "tour":
      return isPr ? "Tour · PR Diff" : "Tour · Local branch";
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

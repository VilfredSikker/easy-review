import { diffSourceOf } from "./diffSource";
import type { PageView } from "./pageTypes";

export type ReviewScope = "branch" | "unstaged" | "staged";

function sourceOf(mode: string | undefined): string | undefined {
  return mode === undefined ? undefined : diffSourceOf(mode as PageView["mode"], undefined);
}

/** Maps snapshot diff mode to the scope string passed to Tauri AI commands. */
export function reviewScopeFromMode(raw: string | undefined): ReviewScope | null {
  const mode = sourceOf(raw);
  if (mode === "pr" || mode === "branch") return "branch";
  if (mode === "unstaged" || mode === "staged") return mode;
  return null;
}

export function scopeDescriptionFromMode(raw: string | undefined): string {
  const mode = sourceOf(raw);
  if (mode === "pr") return "PR diff vs base";
  if (mode === "branch") return "All changes vs base";
  if (mode === "unstaged") return "Working tree changes";
  if (mode === "staged") return "Staged changes only";
  return "Switch to All changes, PR Diff, Unstaged, or Staged";
}

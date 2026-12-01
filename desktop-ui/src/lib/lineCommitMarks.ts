import { commitColorVar } from "./commitColors";
import { lineCommitSha, type LineCommits } from "./lineCommits";
import type { CommitSummary, LineSnapshot } from "./types";

export function commitSlots(commits: readonly Pick<CommitSummary, "sha">[]): Map<string, number> {
  return new Map(commits.map((c, i) => [c.sha, i]));
}

export function markLinesActive(
  markLines: boolean,
  selectedSha: string | null | undefined,
  tour: boolean,
): boolean {
  return markLines && !selectedSha && !tour;
}

export function lineCommitColor(
  attribution: LineCommits | null,
  slots: ReadonlyMap<string, number>,
  line: Pick<LineSnapshot, "kind" | "old_num" | "new_num"> | null,
): string | null {
  if (!attribution || !line) return null;
  let sha: string | null = null;
  if (line.kind === "add" && line.new_num != null) sha = lineCommitSha(attribution, "add", line.new_num);
  else if (line.kind === "del" && line.old_num != null) sha = lineCommitSha(attribution, "del", line.old_num);
  if (sha === null) return null;
  const slot = slots.get(sha);
  return slot === undefined ? null : commitColorVar(slot);
}

export interface FileCommitChip {
  sha: string;
  title: string;
  color: string;
}

export function fileCommitChip(
  attribution: LineCommits | null,
  commits: readonly Pick<CommitSummary, "sha" | "title">[],
): FileCommitChip | null {
  if (!attribution) return null;
  const slots = commitSlots(commits);
  for (const sha of attribution.commits) {
    const slot = slots.get(sha);
    if (slot !== undefined) {
      return { sha: sha.slice(0, 7), title: commits[slot].title, color: commitColorVar(slot) };
    }
  }
  return null;
}

export function fileLocalState(
  attribution: LineCommits | null,
  commits: readonly Pick<CommitSummary, "sha" | "unpushed">[],
): "unpushed" | null {
  if (!attribution) return null;
  const unpushed = new Set(commits.filter((c) => c.unpushed).map((c) => c.sha));
  if (unpushed.size === 0) return null;
  return attribution.commits.some((sha) => unpushed.has(sha)) ? "unpushed" : null;
}

export function attributionWanted(
  markActive: boolean,
  commits: readonly Pick<CommitSummary, "unpushed">[],
  tour: boolean,
): boolean {
  if (tour) return false;
  return markActive || commits.some((c) => c.unpushed);
}

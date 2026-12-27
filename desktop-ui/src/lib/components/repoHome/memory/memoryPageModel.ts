import type { Memory } from "$lib/protocol/generated/Memory";
import type { MemoryKind } from "$lib/protocol/generated/MemoryKind";
import type { MemoryRow } from "$lib/protocol/generated/MemoryRow";
import { shortAge } from "$lib/relativeTime";

export type MemoryShow = "waiting" | "kept" | "rejected";

export const KIND_LABEL: Record<MemoryKind, string> = { check: "Check", skip: "Skip", fact: "Fact" };

export interface MemoryPageView {
  waiting: MemoryRow[];
  kept: MemoryRow[];
  rejected: MemoryRow[];
  keepAllOwn: boolean;
  notSent: number;
}

export function parseShow(value: string | null | undefined): MemoryShow {
  return value === "kept" || value === "rejected" ? value : "waiting";
}

export function isFromOwnReview(row: MemoryRow): boolean {
  return row.fromContributor === false && typeof row.proposedBy?.pr === "number";
}

export function memoryPageView(memory: Memory): MemoryPageView {
  const of = (...statuses: MemoryRow["status"][]) => memory.entries.filter((row) => statuses.includes(row.status));
  const waiting = of("waiting");
  return {
    waiting,
    kept: of("kept", "disabled"),
    rejected: of("rejected"),
    keepAllOwn: waiting.some(isFromOwnReview),
    notSent: memory.notSent,
  };
}

export function scopeLabel(row: MemoryRow): string {
  return row.scope ?? "Whole repository";
}

export function sourceLabel(row: MemoryRow): string {
  const edited = row.edited && row.source !== "user" ? " · edited" : "";
  switch (row.source) {
    case "setup":
      return `Setup${edited}`;
    case "learned":
      return `Learned, kept by you${edited}`;
    case "agent":
      return `Agent, kept by you${edited}`;
    case "user":
      return row.evidence > 0 ? "You · dismissed and remembered why" : "You";
    default:
      return `Other${edited}`;
  }
}

function flowName(flow: string): string {
  const words = flow.replace(/[-_]+/g, " ").trim();
  return words ? words[0].toUpperCase() + words.slice(1) : "an agent";
}

function evidenceSummary(row: MemoryRow): string | null {
  const items = row.evidenceDetail ?? [];
  if (items.length === 0) return null;
  const prs = [...new Set(items.flatMap((item) => (item.pr === null ? [] : [item.pr])))];
  const findings = `${items.length} finding${items.length === 1 ? "" : "s"}`;
  return prs.length === 0 ? `from ${findings}` : `from ${findings} on PR ${prs.map((pr) => `#${pr}`).join(", ")}`;
}

function proposer(row: MemoryRow): string {
  if (row.proposedBy) {
    const pr = row.proposedBy.pr === null ? "" : ` on PR #${row.proposedBy.pr}`;
    return `Proposed by ${flowName(row.proposedBy.flow)}${pr}`;
  }
  return row.source === "learned" ? "Learned from dismissed findings" : "Proposed by an agent";
}

export const GITHUB_VOTES_FLOW = "setup_github_feedback";

export function isFromGithubVotes(row: MemoryRow): boolean {
  return row.proposedBy?.flow === GITHUB_VOTES_FLOW;
}

function onPrs(prs: number[]): string | null {
  return prs.length === 0 ? null : `on PR${prs.length === 1 ? "" : "s"} ${prs.map((pr) => `#${pr}`).join(", ")}`;
}

function votesLine(by: NonNullable<MemoryRow["proposedBy"]>): string | null {
  const { votesUp, votesDown } = by;
  if (votesUp === undefined || votesDown === undefined) return null;
  const on = onPrs(by.prs);
  return `voted down ${votesDown} of ${votesUp + votesDown} times${on ? ` ${on}` : ""}`;
}

export function githubVotesLine(row: MemoryRow): string | null {
  if (!row.proposedBy || !isFromGithubVotes(row)) return null;
  return ["From GitHub votes at setup", votesLine(row.proposedBy)].filter(Boolean).join(" · ");
}

export const GITHUB_REPLIES_FLOW = "github_replies";

function githubRepliesLine(row: MemoryRow): string | null {
  if (row.proposedBy?.flow !== GITHUB_REPLIES_FLOW) return null;
  return ["From GitHub replies at setup", onPrs(row.proposedBy.prs)].filter(Boolean).join(" · ");
}

export function provenanceLine(row: MemoryRow): string {
  const github = githubVotesLine(row) ?? githubRepliesLine(row);
  if (github) return github;
  return [proposer(row), evidenceSummary(row)].filter(Boolean).join(" · ");
}

export function usedLabel(row: MemoryRow): string {
  return row.used30d === null ? "—" : String(row.used30d);
}

export function lastUsedLabel(row: MemoryRow, now: number = Date.now()): string {
  if (row.lastUsed === null) return "—";
  const age = shortAge(row.lastUsed, now);
  if (age === "") return "—";
  return age === "now" ? "just now" : `${age} ago`;
}

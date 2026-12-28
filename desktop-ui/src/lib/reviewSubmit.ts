import type { GithubStatusRecord } from "./pageTypes";

export interface PendingReview {
  pr_number: number;
  review_id: number | null;
  comments: PendingReviewComment[];
  viewer: string | null;
  review_request: { requested_by: string; requested_at: string } | null;
}

export interface PendingReviewComment {
  id: string;
  database_id: number | null;
  path: string;
  line: number | null;
  start_line: number | null;
  side: "LEFT" | "RIGHT" | string;
  body: string;
}

export interface ReviewLineTarget {
  file: string;
  lineNum: number;
  lineNumEnd: number | null;
  side: "LEFT" | "RIGHT" | null;
}

export interface SingleCommentDraft {
  key: string;
  id: string;
}

export const SINGLE_COMMENT_DRAFT_CAP = 64;

export class SingleCommentDrafts {
  private readonly held = new Map<string, string>();

  constructor(private readonly fresh: () => string) {}

  take(tab: number | null, scope: string | null, target: ReviewLineTarget): SingleCommentDraft {
    const pr = scope == null ? null : pendingReviewNumber(scope);
    const key = JSON.stringify([tab, pr, target.file, target.lineNum, target.lineNumEnd, target.side]);
    const known = this.held.get(key);
    if (known) return { key, id: known };
    const id = this.fresh();
    this.held.set(key, id);
    while (this.held.size > SINGLE_COMMENT_DRAFT_CAP) {
      const oldest = this.held.keys().next().value;
      if (oldest === undefined) break;
      this.held.delete(oldest);
    }
    return { key, id };
  }

  landed(draft: SingleCommentDraft): void {
    if (this.held.get(draft.key) === draft.id) this.held.delete(draft.key);
  }
}

export type ReviewDecision = "comment" | "approve" | "changes";

export const REVIEW_DECISIONS: readonly {
  id: ReviewDecision;
  label: string;
  description: string;
  event: "COMMENT" | "APPROVE" | "REQUEST_CHANGES";
}[] = [
  { id: "comment", label: "Comment", description: "Submit general feedback without explicit approval.", event: "COMMENT" },
  { id: "approve", label: "Approve", description: "Give your approval to merge these changes.", event: "APPROVE" },
  { id: "changes", label: "Request changes", description: "Submit feedback that must be addressed before merging.", event: "REQUEST_CHANGES" },
];

const DECISION_DONE: Record<ReviewDecision, string> = {
  comment: "Commented",
  approve: "Approved",
  changes: "Changes requested",
};

export const NO_PR_REASON = "No pull request for this branch — open one to review on GitHub";
export const OWN_PR_REASON = "GitHub does not allow approving your own PR";

export interface Gate {
  enabled: boolean;
  reason: string | null;
}

export function reviewGate(prNumber: number | null, github: GithubStatusRecord | null | undefined): Gate {
  if (prNumber == null) return { enabled: false, reason: NO_PR_REASON };
  if (github && github.number === prNumber && github.state !== "OPEN") {
    return { enabled: false, reason: `This PR is ${github.state.toLowerCase()}` };
  }
  return { enabled: true, reason: null };
}

export const PENDING_REVIEW_SINGLE_REASON =
  "You have a pending review — add this to it or submit the review first";

// ADR 0040
export function singleCommentBlockedReason(gate: Gate, review: PendingReview | null): string | null {
  if (!gate.enabled) return gate.reason;
  if (review?.review_id != null) return PENDING_REVIEW_SINGLE_REASON;
  return null;
}

export function decisionBlockedReason(
  decision: ReviewDecision,
  github: GithubStatusRecord | null | undefined,
): string | null {
  if (decision === "approve" && github?.is_authored_by_me) return OWN_PR_REASON;
  return null;
}

export function submitBlockedReason(
  decision: ReviewDecision,
  pendingCount: number,
  summary: string,
  github: GithubStatusRecord | null | undefined,
): string | null {
  const blocked = decisionBlockedReason(decision, github);
  if (blocked) return blocked;
  if (decision !== "approve" && pendingCount === 0 && summary.trim() === "") {
    return "Add a summary or a line comment first";
  }
  return null;
}

export function initialDecision(github: GithubStatusRecord | null | undefined): ReviewDecision {
  return decisionBlockedReason("approve", github) ? "comment" : "approve";
}

export function decisionEvent(decision: ReviewDecision): string {
  return REVIEW_DECISIONS.find((d) => d.id === decision)?.event ?? "COMMENT";
}

const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? "" : "s"}`;

export function submittedToast(decision: ReviewDecision, count: number): string {
  return `Review submitted · ${DECISION_DONE[decision]}${count ? ` with ${plural(count, "comment")}` : ""}`;
}

export function addedToast(count: number): string {
  return `Added to your pending review · ${count} pending, submit from Review`;
}

export function submitFootnote(count: number): string {
  return count ? `${plural(count, "comment")} will be posted with your review` : "Posts to GitHub as you";
}

export function composerReviewLabel(count: number): string {
  return count ? "Add review comment" : "Start a review";
}

export function pendingCommentWhere(c: PendingReviewComment): string {
  const name = c.path.split("/").pop() || c.path;
  if (c.line == null) return name;
  const range = c.start_line != null && c.start_line < c.line ? `L${c.start_line}–${c.line}` : `L${c.line}`;
  return `${name}:${range}`;
}

export function pendingThreadIds(review: PendingReview | null): Set<string> {
  const ids = new Set<string>();
  for (const c of review?.comments ?? []) {
    if (c.database_id != null) ids.add(`gh-${c.database_id}`);
  }
  return ids;
}

export function pendingReviewKey(
  prNumber: number | null,
  github: GithubStatusRecord | null | undefined,
): string | null {
  if (prNumber == null) return null;
  const repo = github && github.number === prNumber ? `${github.owner}/${github.repo}` : "";
  return `${repo}#${prNumber}`;
}

export interface PendingReviewScope {
  tab: number | null;
  key: string | null;
  full?: string | null;
}

export function pendingReviewNumber(key: string): number | null {
  const number = Number(key.slice(key.lastIndexOf("#") + 1));
  return Number.isInteger(number) ? number : null;
}

export function samePendingReview(earlier: PendingReviewScope, later: PendingReviewScope): boolean {
  if (earlier.tab !== later.tab) return false;
  if (earlier.key === later.key) return true;
  if (earlier.key == null || later.key == null) return false;
  if (earlier.key.startsWith("#")) {
    return later.key.endsWith(earlier.key) && (earlier.full == null || earlier.full === later.key);
  }
  return later.key.startsWith("#") && earlier.key.endsWith(later.key);
}

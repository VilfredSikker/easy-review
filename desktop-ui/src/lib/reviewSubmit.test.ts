import { describe, expect, it } from "vitest";
import {
  NO_PR_REASON,
  OWN_PR_REASON,
  PENDING_REVIEW_SINGLE_REASON,
  composerReviewLabel,
  decisionEvent,
  initialDecision,
  pendingCommentWhere,
  pendingReviewKey,
  pendingThreadIds,
  pendingReviewNumber,
  samePendingReview,
  reviewGate,
  singleCommentBlockedReason,
  SingleCommentDrafts,
  SINGLE_COMMENT_DRAFT_CAP,
  submitBlockedReason,
  submitFootnote,
  submittedToast,
  type PendingReview,
  type PendingReviewComment,
} from "./reviewSubmit";
import type { GithubStatusRecord } from "./pageTypes";

const gh = (over: Partial<GithubStatusRecord> = {}) =>
  ({ owner: "o", repo: "r", number: 7, state: "OPEN", is_authored_by_me: false, ...over }) as GithubStatusRecord;

const comment = (over: Partial<PendingReviewComment> = {}): PendingReviewComment => ({
  id: "PRRC_1",
  database_id: 11,
  path: "src/lib/a.ts",
  line: 12,
  start_line: null,
  side: "RIGHT",
  body: "why?",
  ...over,
});

describe("reviewGate", () => {
  it("disables with the reason when there is no PR", () => {
    expect(reviewGate(null, null)).toEqual({ enabled: false, reason: NO_PR_REASON });
  });

  it("disables a merged or closed PR, enables an open one", () => {
    expect(reviewGate(7, gh({ state: "MERGED" })).reason).toBe("This PR is merged");
    expect(reviewGate(7, gh()).enabled).toBe(true);
    expect(reviewGate(8, gh({ state: "CLOSED" })).enabled).toBe(true);
  });
});

describe("submitBlockedReason", () => {
  it("refuses approving your own PR", () => {
    expect(submitBlockedReason("approve", 0, "", gh({ is_authored_by_me: true }))).toBe(OWN_PR_REASON);
    expect(initialDecision(gh({ is_authored_by_me: true }))).toBe("comment");
    expect(initialDecision(gh())).toBe("approve");
  });

  it("needs a summary or a comment for Comment and Request changes", () => {
    expect(submitBlockedReason("comment", 0, "  ", gh())).not.toBeNull();
    expect(submitBlockedReason("changes", 0, "", gh())).not.toBeNull();
    expect(submitBlockedReason("changes", 1, "", gh())).toBeNull();
    expect(submitBlockedReason("comment", 0, "lgtm", gh())).toBeNull();
    expect(submitBlockedReason("approve", 0, "", gh())).toBeNull();
  });
});

describe("labels", () => {
  it("maps decisions to GitHub events", () => {
    expect(decisionEvent("changes")).toBe("REQUEST_CHANGES");
    expect(decisionEvent("approve")).toBe("APPROVE");
  });

  it("words the toast and footnote by count", () => {
    expect(submittedToast("approve", 0)).toBe("Review submitted · Approved");
    expect(submittedToast("changes", 2)).toBe("Review submitted · Changes requested with 2 comments");
    expect(submitFootnote(1)).toBe("1 comment will be posted with your review");
    expect(submitFootnote(0)).toBe("Posts to GitHub as you");
    expect(composerReviewLabel(0)).toBe("Start a review");
    expect(composerReviewLabel(3)).toBe("Add review comment");
  });

  it("names a pending comment by file and range", () => {
    expect(pendingCommentWhere(comment())).toBe("a.ts:L12");
    expect(pendingCommentWhere(comment({ start_line: 10 }))).toBe("a.ts:L10–12");
    expect(pendingCommentWhere(comment({ line: null }))).toBe("a.ts");
  });
});

describe("pending identity", () => {
  it("derives the pulled thread ids", () => {
    const review: PendingReview = {
      pr_number: 7,
      review_id: 3,
      comments: [comment(), comment({ id: "PRRC_2", database_id: null })],
      viewer: "me",
      review_request: null,
    };
    expect([...pendingThreadIds(review)]).toEqual(["gh-11"]);
    expect(pendingThreadIds(null).size).toBe(0);
  });

  it("keys the draft by repo and PR", () => {
    expect(pendingReviewKey(null, gh())).toBeNull();
    expect(pendingReviewKey(7, gh())).toBe("o/r#7");
    expect(pendingReviewKey(9, gh())).toBe("#9");
  });

  it("treats a key that learned or lost its repo on the same tab as the same review", () => {
    const on = (tab: number | null, key: string | null) => ({ tab, key });
    expect(samePendingReview(on(1, "#7"), on(1, "o/r#7"))).toBe(true);
    expect(samePendingReview(on(1, "o/r#7"), on(1, "#7"))).toBe(true);
    expect(samePendingReview(on(1, "o/r#17"), on(1, "#7"))).toBe(false);
    expect(samePendingReview(on(1, "#7"), on(1, "o/r#17"))).toBe(false);
    expect(samePendingReview(on(1, "o/r#7"), on(1, "x/y#7"))).toBe(false);
    expect(samePendingReview(on(1, "#7"), on(1, null))).toBe(false);
  });

  it("carries a bare key only to the repo the tab last named", () => {
    expect(samePendingReview({ tab: 1, key: "#7", full: "o/r#7" }, { tab: 1, key: "o/r#7" })).toBe(true);
    expect(samePendingReview({ tab: 1, key: "#7", full: "o/r#7" }, { tab: 1, key: "x/y#7" })).toBe(false);
    expect(samePendingReview({ tab: 1, key: "#7", full: null }, { tab: 1, key: "x/y#7" })).toBe(true);
  });

  it("reads the PR number from a key", () => {
    expect(pendingReviewNumber("o/r#7")).toBe(7);
    expect(pendingReviewNumber("#12")).toBe(12);
  });

  it("never carries a review from one tab's PR to another tab's PR with the same number", () => {
    expect(samePendingReview({ tab: 1, key: "#7" }, { tab: 2, key: "y/z#7" })).toBe(false);
    expect(samePendingReview({ tab: 1, key: "x/y#7" }, { tab: 2, key: "x/y#7" })).toBe(false);
  });
});

describe("singleCommentBlockedReason", () => {
  const open = { enabled: true, reason: null };
  const review = (over: Partial<PendingReview> = {}): PendingReview => ({
    pr_number: 7,
    review_id: null,
    comments: [],
    viewer: "me",
    review_request: null,
    ...over,
  });

  it("allows a single comment when no review has been started", () => {
    expect(singleCommentBlockedReason(open, null)).toBeNull();
    expect(singleCommentBlockedReason(open, review())).toBeNull();
  });

  it("refuses while a pending review exists, even once its comments are removed", () => {
    expect(singleCommentBlockedReason(open, review({ review_id: 5, comments: [comment()] }))).toBe(
      PENDING_REVIEW_SINGLE_REASON,
    );
    expect(singleCommentBlockedReason(open, review({ review_id: 5 }))).toBe(PENDING_REVIEW_SINGLE_REASON);
  });

  it("gives the gate's reason first", () => {
    expect(singleCommentBlockedReason({ enabled: false, reason: NO_PR_REASON }, review({ review_id: 5 }))).toBe(
      NO_PR_REASON,
    );
  });
});

describe("SingleCommentDrafts", () => {
  const target = { file: "src/ledger.rs", lineNum: 4, lineNumEnd: null, side: "RIGHT" as const };
  const drafts = () => {
    let n = 0;
    return new SingleCommentDrafts(() => `c-${++n}`);
  };

  it("keeps the client id for a resend to the same line, so the service can reconcile it", () => {
    const held = drafts();
    const first = held.take(1, "northwind/ledger#7", target);
    expect(held.take(1, "northwind/ledger#7", target)).toEqual(first);
  });

  it("starts a new client id for another line, another PR or another tab", () => {
    const held = drafts();
    const first = held.take(1, "northwind/ledger#7", target);
    const ids = [
      held.take(1, "northwind/ledger#7", { ...target, lineNum: 5 }).id,
      held.take(1, "northwind/ledger#8", target).id,
      held.take(2, "northwind/ledger#7", target).id,
    ];
    expect(new Set([first.id, ...ids]).size).toBe(4);
  });

  it("keeps A's id after a post on B, so resending A reuses it", () => {
    const held = drafts();
    const a = held.take(1, "northwind/ledger#7", target);
    const b = held.take(1, "northwind/ledger#7", { ...target, lineNum: 9 });
    held.landed(b);
    expect(held.take(1, "northwind/ledger#7", target).id).toBe(a.id);
  });

  it("drops an id only when its own post lands", () => {
    const held = drafts();
    const a = held.take(1, "northwind/ledger#7", target);
    held.take(1, "northwind/ledger#7", { ...target, lineNum: 9 });
    held.landed(a);
    expect(held.take(1, "northwind/ledger#7", target).id).not.toBe(a.id);
    expect(held.take(1, "northwind/ledger#7", { ...target, lineNum: 9 }).id).toBe("c-2");
  });

  it("keeps the id when the key gains its repo once GitHub info loads", () => {
    const held = drafts();
    const first = held.take(1, "#7", target);
    expect(held.take(1, "northwind/ledger#7", target).id).toBe(first.id);
  });

  it("holds at most the cap, dropping the oldest", () => {
    const held = drafts();
    const first = held.take(1, "northwind/ledger#7", target);
    for (let line = 100; line < 100 + SINGLE_COMMENT_DRAFT_CAP; line++) {
      held.take(1, "northwind/ledger#7", { ...target, lineNum: line });
    }
    expect(held.take(1, "northwind/ledger#7", target).id).not.toBe(first.id);
  });
});

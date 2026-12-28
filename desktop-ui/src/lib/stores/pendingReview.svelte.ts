import { untrack } from "svelte";
import { app } from "./app.svelte";
import { pageView } from "./pageView.svelte";
import { addPendingReviewComment, getPendingReview, removePendingReviewComment } from "./githubResource.svelte";
import { RecentPendingReviews } from "$lib/recentPendingReviews";
import type { PageView } from "$lib/pageTypes";
import { resolveActivePrNumber } from "$lib/prUrl";
import { newCommentClientId } from "$lib/optimisticComment";
import {
  addedToast,
  decisionEvent,
  initialDecision,
  pendingReviewKey,
  pendingReviewNumber,
  pendingThreadIds,
  samePendingReview,
  singleCommentDraft,
  submittedToast,
  type SingleCommentDraft,
  type PendingReview,
  type PendingReviewScope,
  type ReviewDecision,
  type ReviewLineTarget,
} from "$lib/reviewSubmit";

class PendingReviewStore {
  private readonly recent = new RecentPendingReviews<PendingReview>();
  private full: string | null = null;
  private single: SingleCommentDraft | null = null;
  review = $state<PendingReview | null>(null);
  key = $state<string | null>(null);
  tab = $state<number | null>(null);
  loading = $state(false);
  busy = $state(false);
  error = $state<string | null>(null);

  open = $state(false);
  decision = $state<ReviewDecision>("approve");
  summary = $state("");

  get count(): number {
    return this.review?.comments.length ?? 0;
  }

  get threadIds(): Set<string> {
    return pendingThreadIds(this.review);
  }

  isPending(threadId: string): boolean {
    return this.threadIds.has(threadId);
  }

  follow(key: string | null, tab: number | null): void {
    if (key === this.key && tab === this.tab) return;
    const carried = samePendingReview(this.scope, { tab, key });
    if (tab !== this.tab) this.full = null;
    if (key && !key.startsWith("#")) this.full = key;
    this.key = key;
    this.tab = tab;
    if (carried) return;
    this.review = null;
    this.error = null;
    this.summary = "";
    this.open = false;
    const held = key && !key.startsWith("#") ? this.recent.get(key) : undefined;
    if (held) this.review = held;
    else if (key) void this.refresh();
  }

  private hold(scope: PendingReviewScope, review: PendingReview): boolean {
    if (!scope.key || pendingReviewNumber(scope.key) !== review.pr_number) return false;
    if (scope.key && !scope.key.startsWith("#")) this.recent.put(scope.key, review);
    if (samePendingReview(scope, this.scope)) this.review = review;
    return true;
  }

  private get scope(): PendingReviewScope {
    return { tab: this.tab, key: this.key, full: this.full };
  }

  async refresh(): Promise<void> {
    const scope = this.scope;
    if (!scope.key) return;
    this.loading = true;
    try {
      const review = await getPendingReview();
      const held = this.hold(scope, review);
      if (samePendingReview(scope, this.scope)) {
        this.error = held ? null : `GitHub answered for PR #${review.pr_number}. Open this again to retry.`;
      }
    } catch (e) {
      if (samePendingReview(scope, this.scope)) this.error = String(e);
    } finally {
      if (samePendingReview(scope, this.scope)) this.loading = false;
    }
  }

  show(): void {
    this.decision = initialDecision(pageView.current?.github);
    this.open = true;
    void this.refresh();
  }

  toggle(): void {
    if (this.open) this.open = false;
    else this.show();
  }

  async add(target: ReviewLineTarget, text: string): Promise<boolean> {
    const scope = this.scope;
    this.busy = true;
    try {
      const review = await addPendingReviewComment(target, text);
      this.hold(scope, review);
      app.showToast("success", addedToast(review.comments.length), undefined, {
        action: { label: "Review", onClick: () => this.show() },
      });
      void app.cmd("pull_github_comments", { force: true });
      return true;
    } catch (e) {
      app.showToast("error", String(e));
      return false;
    } finally {
      this.busy = false;
    }
  }

  async postSingle(target: ReviewLineTarget, text: string): Promise<boolean> {
    this.busy = true;
    const draft = singleCommentDraft(this.single, this.key, target, newCommentClientId);
    this.single = draft;
    try {
      await app.cmd("post_github_line_comment", { target, text, id: draft.id }, { throwOnError: true });
      if (this.single === draft) this.single = null;
      app.showToast("success", "Comment posted to GitHub");
      void app.cmd("pull_github_comments", { force: true });
      return true;
    } catch {
      return false;
    } finally {
      this.busy = false;
    }
  }

  async remove(commentId: string): Promise<void> {
    const scope = this.scope;
    this.busy = true;
    try {
      const review = await removePendingReviewComment(commentId);
      this.hold(scope, review);
      void app.cmd("pull_github_comments", { force: true });
    } catch (e) {
      app.showToast("error", String(e));
    } finally {
      this.busy = false;
    }
  }

  async submit(): Promise<void> {
    const decision = this.decision;
    const count = this.count;
    const key = this.key;
    this.busy = true;
    try {
      await app.cmd(
        "submit_pending_review",
        {
          mode: decisionEvent(decision),
          summary: this.summary,
          expectedHead: pageView.current?.built_from_head_oid ?? pageView.current?.pr_diff_head_oid ?? "",
        },
        { throwOnError: true },
      );
    } catch {
      return;
    } finally {
      this.busy = false;
    }
    if (key) this.recent.forget(key);
    this.open = false;
    this.summary = "";
    app.showToast("success", submittedToast(decision, count));
    void this.refresh();
    void app.cmd("pull_github_comments", { force: true });
  }
}

export const pendingReview = new PendingReviewStore();

export function followActivePendingReview(view: () => PageView | null, tab: () => number | null): void {
  const key = $derived.by(() => {
    const current = view();
    return pendingReviewKey(resolveActivePrNumber(current), current?.github);
  });
  $effect(() => {
    const next = key;
    const active = tab();
    untrack(() => pendingReview.follow(next, active));
  });
}

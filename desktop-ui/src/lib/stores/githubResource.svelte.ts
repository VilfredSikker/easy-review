import { resourceClient } from "$lib/protocol/client";
import type { ErError } from "$lib/protocol/generated/ErError";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { PendingReview, ReviewLineTarget } from "$lib/reviewSubmit";
import { app } from "./app.svelte";
import { GithubWrites, reviewLine } from "./githubWrites";
import { pageView } from "./pageView.svelte";
import { resources } from "./resourceStore";
import { tabsResource } from "./tabsResource.svelte";

const client = resourceClient();

export const githubWrites = new GithubWrites({ store: resources, activeKey: () => tabsResource.activeKey });

app.routeCmds((command, args) => githubWrites.route(command, args));

function sentTab(): TabKey | null {
  return tabsResource.activeKey;
}

/** A refusal as the old commands reject: its text. */
async function asText<T>(run: () => Promise<T>): Promise<T> {
  try {
    return await run();
  } catch (e) {
    throw (e as ErError).message ?? String(e);
  }
}

export async function getPendingReview(): Promise<PendingReview> {
  const tab = sentTab();
  if (tab === null) throw new Error("No GitHub PR detected for the active tab");
  const [entry] = await asText(() => client.fetch([{ kind: "pending_review", tab }]));
  if (entry.value.kind !== "pending_review") throw new Error("not a pending review");
  return entry.value as unknown as PendingReview;
}

export async function addPendingReviewComment(target: ReviewLineTarget, text: string): Promise<PendingReview> {
  const tab = sentTab();
  if (tab === null) throw new Error("No GitHub PR detected for the active tab");
  const expectedHead = pageView.current?.built_from_head_oid ?? pageView.current?.pr_diff_head_oid ?? "";
  await asText(() =>
    githubWrites.send({ kind: "add_pending_review_comment", tab, target: reviewLine(target), body: text, expectedHead }),
  );
  return getPendingReview();
}

export async function removePendingReviewComment(commentId: string): Promise<PendingReview> {
  const tab = sentTab();
  if (tab === null) throw new Error("No GitHub PR detected for the active tab");
  await asText(() => githubWrites.send({ kind: "remove_pending_review_comment", tab, commentId }));
  return getPendingReview();
}

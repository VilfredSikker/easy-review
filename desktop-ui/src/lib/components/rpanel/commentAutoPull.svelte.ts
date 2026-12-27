// ADR 0127
import { untrack } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import { app } from "$lib/stores/app.svelte";
import { pageView } from "$lib/stores/pageView.svelte";
import { commentAutoPullKey } from "$lib/prUrl";
import { CommentPulls, type CommentPullStatus } from "./commentPulls";
import { autoPullWhileMounted, followShownPr } from "./commentPullScope.svelte";

const pulls = new CommentPulls(new SvelteMap<string, CommentPullStatus>());

const currentKey = () => commentAutoPullKey(pageView.current);

function pull(args?: { force: true }): Promise<void> {
  return pulls.run(currentKey(), () => app.cmd("pull_github_comments", args, { throwOnError: true }), currentKey);
}

export function pullCommentsNow(): Promise<void> {
  return pull({ force: true });
}

export function commentPullStatus(): CommentPullStatus | null {
  return pulls.status(currentKey());
}

export function useShownPrForComments(): void {
  followShownPr(pulls, currentKey);
}

export function useCommentAutoPull(): void {
  autoPullWhileMounted(pulls, currentKey, () => untrack(() => void pull()));
}

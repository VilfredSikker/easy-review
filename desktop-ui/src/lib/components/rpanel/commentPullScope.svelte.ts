import type { CommentPulls } from "./commentPulls";

export function followShownPr(pulls: CommentPulls, key: () => string | null): void {
  $effect(() => pulls.show(key()));
  $effect(() => () => pulls.show(null));
}

export function autoPullWhileMounted(pulls: CommentPulls, key: () => string | null, pull: () => void): void {
  $effect(() => {
    const current = key();
    if (current && pulls.autoPullDue(current)) pull();
  });
}

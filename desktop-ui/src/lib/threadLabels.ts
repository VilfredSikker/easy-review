import { threadAnchorEnd } from "$lib/diffAnnotations";
import type { ThreadView } from "$lib/pageTypes";

type ThreadLineRef = Pick<ThreadView, "line" | "line_end">;

/** Line suffix only: `36` or `36–41` (for `basename(file):suffix`). */
export function threadLineRefSuffix(thread: ThreadLineRef): string {
  if (thread.line <= 0) return "";
  const end = threadAnchorEnd(thread as ThreadView);
  return thread.line === end ? `${thread.line}` : `${thread.line}–${end}`;
}

import type { ThreadSnapshot } from "$lib/types";
import { sameAuthor } from "$lib/reviewerComments";

export function threadsByAuthor<T extends Pick<ThreadSnapshot, "kind" | "root" | "replies">>(
  threads: readonly T[],
  author: string | null,
): T[] {
  if (!author) return [...threads];
  return threads.filter(
    (t) =>
      t.kind === "comment" &&
      (sameAuthor(t.root.author, author) ||
        t.replies.some((r) => r.kind !== "ai" && sameAuthor(r.author, author))),
  );
}

import type { PageView, FileView, ThreadView } from "./pageTypes";

export function isDocumentAnchored(
  thread: Pick<ThreadView, "id" | "kind" | "file" | "line">,
  files: readonly FileView[] | undefined,
): boolean {
  if (thread.kind === "comment" || thread.line <= 0) return false;
  const file = files?.find((f) => f.path === thread.file);
  if (!file || file.is_lazy_stub || file.compacted || file.hunks_omitted) return false;
  return !file.hunks.some((h) => h.threads.some((t) => t.id === thread.id));
}

function findThread(snapshot: PageView, id: string): ThreadView | undefined {
  const flat = snapshot.ai.threads.find((t) => t.id === id);
  if (flat) return flat;
  for (const file of snapshot.files) {
    for (const hunk of file.hunks) {
      const held = hunk.threads.find((t) => t.id === id);
      if (held) return held;
    }
  }
  return undefined;
}

export function ownReplyCount(snapshot: PageView | null, threadId: string, text: string): number {
  if (!snapshot) return 0;
  const thread = findThread(snapshot, threadId);
  if (!thread) return 0;
  return thread.replies.filter((r) => r.kind === "you" && r.body_markdown.trim() === text).length;
}

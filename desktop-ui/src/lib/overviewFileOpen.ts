import { tick } from "svelte";
import { asErError } from "$lib/protocol/client";
import { app } from "$lib/stores/app.svelte";
import { pageView } from "$lib/stores/pageView.svelte";
import type { DiffLists } from "$lib/diffList/diffLists.svelte";
import type { Navigator } from "$lib/nav/navigator";
import { showReviewPage } from "$lib/stores/showReviewPage";
import { openSource as openFile } from "$lib/tabCommands";
import type { FileView } from "$lib/pageTypes";

/** ⌘-click (Ctrl-click off macOS) asks for the source rather than the diff,
 *  as the branch bar's links did before the top bar replaced it. */
export function wantsSource(e: MouseEvent | KeyboardEvent | undefined): boolean {
  return !!e && (e.metaKey || e.ctrlKey);
}

async function openSource(file: FileView): Promise<void> {
  await app.cmd("select_file", { idx: file.source_index });
  try {
    const res = await openFile("open_source", { path: file.path, line: file.hunks[0]?.new_start ?? null });
    if (res.kind === "needs_checkout") app.showToast("info", "Create editable worktree to open locally");
  } catch (err) {
    app.showToast("error", `Open source: ${asErError(err).message}`);
  }
}

/**
 * A file named on the Overview, where no diff is mounted: a plain click shows
 * the diff at that file, ⌘-click opens the file itself (the local checkout in
 * the editor, else the file on GitHub) and leaves the Overview where it is.
 */
export async function openOverviewFile(
  nav: Navigator,
  lists: Pick<DiffLists, "activeDiff">,
  path: string,
  e?: MouseEvent,
): Promise<void> {
  const file = pageView.current?.files.find((f) => f.path === path);
  if (!file) return;
  if (wantsSource(e)) return openSource(file);
  await showReviewPage(nav, "diff");
  await tick();
  await app.cmd("select_file", { idx: file.source_index });
  await tick();
  await lists.activeDiff().nav.scrollToFile(path);
}

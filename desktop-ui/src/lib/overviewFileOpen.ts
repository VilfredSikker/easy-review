import { tick } from "svelte";
import { app } from "$lib/stores/app.svelte";
import { pageView } from "$lib/stores/pageView.svelte";
import type { DiffLists } from "$lib/diffList/diffLists.svelte";
import type { Navigator } from "$lib/nav/navigator";
import { showPage } from "$lib/nav/entryPoints";
import { openSourceAt } from "$lib/sourceOpen";
import type { FileView } from "$lib/pageTypes";

export function wantsSource(e: MouseEvent | KeyboardEvent | undefined): boolean {
  return !!e && (e.metaKey || e.ctrlKey);
}

async function openSource(file: FileView): Promise<void> {
  await app.cmd("select_file", { idx: file.source_index });
  await openSourceAt({ path: file.path, line: file.hunks[0]?.new_start ?? null }, app.showToast.bind(app));
}

export async function openOverviewFile(
  nav: Navigator,
  lists: Pick<DiffLists, "activeDiff">,
  path: string,
  e?: MouseEvent,
): Promise<void> {
  const file = pageView.current?.files.find((f) => f.path === path);
  if (!file) return;
  if (wantsSource(e)) return openSource(file);
  await showPage(nav, "diff");
  await tick();
  await app.cmd("select_file", { idx: file.source_index });
  await tick();
  await lists.activeDiff().nav.scrollToFile(path);
}

import { tick } from "svelte";
import { app } from "$lib/stores/app.svelte";
import { pageView } from "$lib/stores/pageView.svelte";
import type { DiffLists } from "$lib/diffList/diffLists.svelte";
import { diffPreview } from "$lib/stores/diffPreview.svelte";
import { loadHashedHunks } from "$lib/stores/diffResource.svelte";
import type { FileView, FlatFinding, ThreadView } from "$lib/pageTypes";

export function jumpTo(id: string): void {
  const el = document.getElementById(id);
  if (!el) return;
  el.scrollIntoView({ behavior: "auto", block: "center" });
  el.classList.remove("flash");
  void el.offsetWidth;
  el.classList.add("flash");
  setTimeout(() => el.classList.remove("flash"), 1300);
}

export async function navigateToThread(thread: ThreadView, lists: Pick<DiffLists, "activeDiff">): Promise<void> {
  const snap = pageView.current;
  if (!snap) return;
  const currentPath = snap.files[snap.selected_file]?.path;
  if (thread.file && thread.file !== currentPath) {
    const f = snap.files.find((file) => file.path === thread.file);
    if (f) {
      await app.cmd("select_file", { idx: f.source_index });
      await tick();
    }
  }
  if (thread.file) {
    if (pageView.current) diffPreview.ensureRaw(pageView.current, thread.file);
    await tick();
    lists.activeDiff().collapse.expand(thread.file);
    const latest = pageView.current;
    const fileSnap = latest?.files.find((f) => f.path === thread.file);
    if (fileSnap?.compacted) {
      await app.cmd("toggle_compacted", { path: fileSnap.path, compacted: false });
      await tick();
    }
    await loadStub(fileSnap);
  }
  const didScroll = await lists.activeDiff().nav.scrollToThread(thread.id);
  if (didScroll) return;

  const owningFinding = snap.ai?.findings.find((f) => f.thread_id === thread.id);
  if (owningFinding) {
    await lists.activeDiff().nav.scrollToFinding(owningFinding.id, { flashId: `finding-${owningFinding.id}` });
  }
}

async function loadStub(file: FileView | undefined): Promise<void> {
  if (!file?.is_lazy_stub) return;
  if (await loadHashedHunks([file])) await tick();
}

export async function navigateToFinding(finding: FlatFinding, lists: Pick<DiffLists, "activeDiff">): Promise<void> {
  const snap = pageView.current;
  if (!snap) return;
  const currentPath = snap.files[snap.selected_file]?.path;
  if (finding.file && finding.file !== currentPath) {
    const f = snap.files.find((file) => file.path === finding.file);
    if (f) {
      await app.cmd("select_file", { idx: f.source_index });
      await tick();
    }
  }
  if (finding.file) {
    if (pageView.current) diffPreview.ensureRaw(pageView.current, finding.file);
    await tick();
    lists.activeDiff().collapse.expand(finding.file);
    const latest = pageView.current;
    const fileSnap = latest?.files.find((f) => f.path === finding.file);
    if (fileSnap?.compacted) {
      await app.cmd("toggle_compacted", { path: fileSnap.path, compacted: false });
      await tick();
    }
    await loadStub(fileSnap);
  }
  await lists.activeDiff().nav.scrollToFinding(finding.id, { flashId: `finding-${finding.id}` });
}

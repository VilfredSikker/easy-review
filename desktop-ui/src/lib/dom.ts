import { tick } from "svelte";
import { app } from "$lib/stores/app.svelte";
import { diffFileCollapse } from "$lib/stores/diffFileCollapse.svelte";
import { diffNav } from "$lib/stores/diffNav.svelte";
import { diffPreview } from "$lib/stores/diffPreview.svelte";
import type { FlatFinding, ThreadSnapshot } from "$lib/types";

export function jumpTo(id: string): void {
  const el = document.getElementById(id);
  if (!el) return;
  el.scrollIntoView({ behavior: "auto", block: "center" });
  el.classList.remove("flash");
  void el.offsetWidth;
  el.classList.add("flash");
  setTimeout(() => el.classList.remove("flash"), 1300);
}

export async function navigateToThread(thread: ThreadSnapshot): Promise<void> {
  const snap = app.snapshot;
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
    if (app.snapshot) diffPreview.ensureRaw(app.snapshot, thread.file);
    await tick();
    diffFileCollapse.expand(thread.file);
    const latest = app.snapshot;
    const fileSnap = latest?.files.find((f) => f.path === thread.file);
    if (fileSnap?.compacted) {
      await app.cmd("toggle_compacted");
      await tick();
    }
  }
  const didScroll = await diffNav.scrollToThread(thread.id);
  if (didScroll) return;

  const owningFinding = snap.ai?.findings.find((f) => f.thread_id === thread.id);
  if (owningFinding) {
    await diffNav.scrollToFinding(owningFinding.id, { flashId: `finding-${owningFinding.id}` });
  }
}

export async function navigateToFinding(finding: FlatFinding): Promise<void> {
  const snap = app.snapshot;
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
    if (app.snapshot) diffPreview.ensureRaw(app.snapshot, finding.file);
    await tick();
    diffFileCollapse.expand(finding.file);
    const latest = app.snapshot;
    const fileSnap = latest?.files.find((f) => f.path === finding.file);
    if (fileSnap?.compacted) {
      await app.cmd("toggle_compacted");
      await tick();
    }
  }
  await diffNav.scrollToFinding(finding.id, { flashId: `finding-${finding.id}` });
}

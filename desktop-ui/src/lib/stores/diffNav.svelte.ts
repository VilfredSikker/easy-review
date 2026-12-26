import { tick } from "svelte";
import { SvelteMap } from "svelte/reactivity";
import type { CrossFileModel } from "$lib/diffRenderModel";
import { nextPillarId, pillarOrder } from "$lib/tourModel";
import type { FileView } from "$lib/pageTypes";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { PendingFile } from "$lib/diffList/pendingTarget";

/**
 * Adapter the DiffView component registers with this store so external callers
 * (dom.ts helpers, keyboard shortcuts, FileTree) can drive scrolling without
 * importing component internals or reaching into the DOM directly.
 *
 * In legacy (non-flat) mode `getModel()` returns `null` and the store falls
 * back to `document.getElementById(...)`, keeping both modes working.
 */
export interface DiffNavigator {
  ensureRaw?(path: string): boolean | Promise<void>;
  getFindingPath?(findingId: string): string | undefined;
  scrollToRow(rowIdx: number, align?: "start" | "center"): void;
  scrollToEdge(to: "top" | "bottom"): void;
  scrollAfterCollapse(collapsedPath: string): Promise<void>;
  requestFileContent(sourceIndex: number): Promise<void>;
  getModel(): CrossFileModel | null;
  getFiles(): FileView[];
  /** The file under the reading line, which `r` marks; null over a pillar header. */
  getVisibleFilePath?(): string | null;
  getActivePillarId?(): string | null;
}

function domFlash(id: string): void {
  if (typeof document === "undefined") return;
  const el = document.getElementById(id);
  if (!el) return;
  el.classList.remove("flash");
  // Force a reflow so the animation restarts when jumping to the same element twice.
  void el.offsetWidth;
  el.classList.add("flash");
  setTimeout(() => el.classList.remove("flash"), 1300);
}

export class DiffNavStore {
  private nav: DiffNavigator | null = null;
  /** Set by scrollToFile/scrollToHunk to override the next snapshot-key restore. */
  pendingScrollPx: number | null = null;
  #pending = new SvelteMap<"file", PendingFile>();
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- bookkeeping nothing draws; reactive, an attach that aims would depend on its own write
  #actedOn = new Map<TabKey, string>();

  get pendingFile(): PendingFile | null {
    return this.#pending.get("file") ?? null;
  }

  set pendingFile(next: PendingFile | null) {
    if (next === null) this.#pending.delete("file");
    else this.#pending.set("file", next);
  }

  aimAtFile(tab: TabKey, path: string): void {
    if (this.#actedOn.get(tab) === path) return;
    this.#actedOn.set(tab, path);
    this.pendingFile = { tab, path };
  }

  wroteFile(tab: TabKey, path: string): void {
    this.#actedOn.set(tab, path);
    this.pendingFile = null;
  }

  register(n: DiffNavigator): void {
    this.nav = n;
  }

  unregister(n?: DiffNavigator): void {
    if (n !== undefined && this.nav !== n) return;
    this.nav = null;
  }

  async scrollAfterCollapse(collapsedPath: string): Promise<void> {
    await this.nav?.scrollAfterCollapse(collapsedPath);
  }

  async scrollToFile(path: string): Promise<void> {
    this.pendingFile = null;
    if (!this.nav) return;
    const model = this.nav.getModel();
    if (model) {
      const row = model.fileStartRow.get(path);
      if (row !== undefined) {
        const top = model.cumulativeOffsets[row] ?? 0;
        this.pendingScrollPx = top;
        this.nav.scrollToRow(row, "start");
        const file = this.nav.getFiles().find((f) => f.path === path);
        if (file?.is_lazy_stub) await this.nav.requestFileContent(file.source_index);
        return;
      }
    }
    // Legacy DOM fallback — also the path when no flat model exists yet.
    if (typeof document !== "undefined") {
      document
        .getElementById(`file-${path}`)
        ?.scrollIntoView({ behavior: "auto", block: "start" });
    }
  }

  scrollToPillar(pillarId: string): boolean {
    const model = this.nav?.getModel();
    const row = model?.pillarStartRow.get(pillarId);
    if (!this.nav || !model || row === undefined) return false;
    this.pendingScrollPx = model.cumulativeOffsets[row] ?? 0;
    this.nav.scrollToRow(row, "start");
    return true;
  }

  scrollToNextPillar(): boolean {
    const model = this.nav?.getModel();
    if (!this.nav || !model) return false;
    const order = pillarOrder(model.pillarStartRow);
    const next = nextPillarId(order, this.nav.getActivePillarId?.() ?? null);
    return next !== null && this.scrollToPillar(next);
  }

  drawnFilePaths(): string[] {
    return this.nav?.getFiles().map((f) => f.path) ?? [];
  }

  visibleFilePath(): string | null {
    return this.nav?.getVisibleFilePath?.() ?? null;
  }

  async scrollToThread(threadId: string, opts: { flashId?: string } = {}): Promise<boolean> {
    const flashId = opts.flashId ?? threadId;
    if (!this.nav) {
      domFlash(flashId);
      return typeof document !== "undefined" && document.getElementById(flashId) !== null;
    }
    const file = this.nav.getFiles().find(f => f.hunks.some(h => h.threads.some(t => t.id === threadId)));
    if (file) { await this.nav.ensureRaw?.(file.path); await tick(); }
    const model = this.nav.getModel();
    if (model) {
      const idx = model.threadRowIndex(threadId);
      if (idx !== null) {
        this.nav.scrollToRow(idx, "center");
        await tick();
        domFlash(flashId);
        return true;
      }
    }
    if (typeof document !== "undefined") {
      const el = document.getElementById(flashId);
      if (el) {
        el.scrollIntoView({ behavior: "auto", block: "center" });
        domFlash(flashId);
        return true;
      }
    }
    return false;
  }

  scrollToEdge(to: "top" | "bottom"): void {
    this.nav?.scrollToEdge(to);
  }

  /**
   * Scroll to the previous or next hunk within a file relative to the current
   * scroll position. `scrollTopPx` should be the raw scrollTop of the diff
   * container (before subtracting the sticky header offset).
   */
  async scrollToAdjacentHunk(path: string, direction: "prev" | "next", scrollTopPx: number): Promise<void> {
    if (!this.nav) return;
    await this.nav.ensureRaw?.(path);
    await tick();
    const model = this.nav.getModel();
    if (!model) return;
    const hunkRows = model.hunkStartRow.get(path);
    if (!hunkRows || hunkRows.length === 0) return;
    const STICKY_HEADER_PX = 40;
    // Offset into the row coordinate space (same adjustment FlatDiffView uses).
    const rowTop = Math.max(0, scrollTopPx - STICKY_HEADER_PX);
    if (direction === "next") {
      for (const rowIdx of hunkRows) {
        const top = model.cumulativeOffsets[rowIdx] ?? 0;
        if (top > rowTop + 4) {
          this.pendingScrollPx = top;
          this.nav.scrollToRow(rowIdx, "start");
          return;
        }
      }
    } else {
      let targetRowIdx: number | null = null;
      for (const rowIdx of hunkRows) {
        const top = model.cumulativeOffsets[rowIdx] ?? 0;
        if (top < rowTop - 4) targetRowIdx = rowIdx;
      }
      if (targetRowIdx !== null) {
        const top = model.cumulativeOffsets[targetRowIdx] ?? 0;
        this.pendingScrollPx = top;
        this.nav.scrollToRow(targetRowIdx, "start");
      }
    }
  }

  async scrollToHunk(path: string, hunkIdx: number): Promise<void> {
    if (!this.nav) return;
    await this.nav.ensureRaw?.(path);
    await tick();
    const model = this.nav.getModel();
    if (!model) return;
    const hunks = model.hunkStartRow.get(path);
    if (!hunks || hunkIdx < 0 || hunkIdx >= hunks.length) {
      const fileRow = model.fileStartRow.get(path);
      if (fileRow !== undefined) {
        const top = model.cumulativeOffsets[fileRow] ?? 0;
        this.pendingScrollPx = top;
        this.nav.scrollToRow(fileRow, "start");
      }
      return;
    }
    const rowIdx = hunks[hunkIdx];
    const top = model.cumulativeOffsets[rowIdx] ?? 0;
    this.pendingScrollPx = top;
    this.nav.scrollToRow(rowIdx, "start");
  }

  async scrollToFinding(findingId: string, opts: { flashId?: string } = {}): Promise<void> {
    const flashId = opts.flashId ?? `finding-${findingId}`;
    if (!this.nav) {
      domFlash(flashId);
      return;
    }
    const path = this.nav.getFindingPath?.(findingId);
    if (path) { await this.nav.ensureRaw?.(path); await tick(); }
    const model = this.nav.getModel();
    if (model) {
      const idx = model.findingRowIndex(findingId);
      if (idx !== null) {
        this.nav.scrollToRow(idx, "center");
        await tick();
        domFlash(flashId);
        return;
      }
    }
    if (typeof document !== "undefined") {
      document
        .getElementById(flashId)
        ?.scrollIntoView({ behavior: "auto", block: "center" });
    }
    domFlash(flashId);
  }
}

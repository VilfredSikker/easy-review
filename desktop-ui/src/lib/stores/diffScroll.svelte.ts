/**
 * Shared store for continuous-scroll diff view.
 *
 * - `scrollTopByMode`: last-known scroll-top per diff mode, so switching tabs
 *   (e.g. branch → unstaged) and back restores position.
 * - `currentFilePath`: idle-debounced file path visible at the top of the flat
 *   diff view (FlatDiffView writes after 200ms scroll silence). Used by
 *   FileTree to highlight and auto-scroll-into-view the viewport file.
 *   Written at most once per 200ms scroll stop — zero writes during active
 *   scrolling preserves 60fps.
 */
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { PendingPillar } from "$lib/diffList/pendingTarget";

type DiffMode = string;

export class DiffScrollStore {
  scrollTopByMode = $state<Record<DiffMode, number>>({});
  currentFilePath = $state<string | null>(null);
  pendingPillar = $state.raw<PendingPillar | null>(null);
  // eslint-disable-next-line svelte/prefer-svelte-reactivity -- bookkeeping nothing draws; reactive, an attach that aims would depend on its own write
  #actedOn = new Map<TabKey, string>();

  aimAtPillar(tab: TabKey, id: string): void {
    if (this.#actedOn.get(tab) === id) return;
    this.#actedOn.set(tab, id);
    this.pendingPillar = { tab, id };
  }

  wrotePillar(tab: TabKey, id: string): void {
    this.#actedOn.set(tab, id);
    this.pendingPillar = null;
  }

  forgetPillar(tab: TabKey): void {
    this.#actedOn.delete(tab);
  }

  setScrollTop(mode: DiffMode, top: number) {
    this.scrollTopByMode[mode] = top;
  }

  getScrollTop(mode: DiffMode): number {
    return this.scrollTopByMode[mode] ?? 0;
  }
}

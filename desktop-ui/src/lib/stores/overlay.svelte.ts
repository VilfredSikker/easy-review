import { getCurrentWindow } from "@tauri-apps/api/window";
import { browserLeaseAcquire, browserLeaseRelease } from "./browserHost";
import { leaseOverlay, type OverlayLease } from "./overlayLease";

let nextModalId = 1;

type ModalEntry = {
  id: number;
  onClose: () => void;
};

class OverlayStore {
  #depth = 0;
  #modalStack: ModalEntry[] = [];

  acquire(): OverlayLease {
    const first = this.#depth === 0;
    this.#depth += 1;
    if (first) void prepareOverlayFocus();
    const lease = leaseOverlay(browserLeaseAcquire, browserLeaseRelease);
    let released = false;
    return {
      ready: lease.ready,
      release: () => {
        if (released) return;
        released = true;
        this.#depth = Math.max(0, this.#depth - 1);
        lease.release();
      },
    };
  }

  registerModal(onClose: () => void): { id: number; unregister: () => void } {
    const id = nextModalId++;
    this.#modalStack.push({ id, onClose });
    return {
      id,
      unregister: () => {
        this.#modalStack = this.#modalStack.filter((modal) => modal.id !== id);
      },
    };
  }

  isTopModal(id: number): boolean {
    return this.#modalStack[this.#modalStack.length - 1]?.id === id;
  }

  dismissTopModal(): boolean {
    const top = this.#modalStack[this.#modalStack.length - 1];
    if (!top) return false;
    top.onClose();
    return true;
  }
}

export const overlay = new OverlayStore();

export function prepareOverlayFocus(): Promise<void> {
  try {
    return getCurrentWindow().setFocus().catch(() => {});
  } catch {
    return Promise.resolve();
  }
}

import { getCurrentWindow } from "@tauri-apps/api/window";
import { browserSuspendForOverlay } from "./browserHost";

let nextModalId = 1;

type ModalEntry = {
  id: number;
  onClose: () => void;
};

class OverlayStore {
  #depth = $state(0);
  #modalStack: ModalEntry[] = [];

  get blocksNativeBrowser(): boolean {
    return this.#depth > 0;
  }

  acquire(): () => void {
    const first = this.#depth === 0;
    this.#depth += 1;
    if (first) void prepareOverlayFocus();
    return () => {
      this.#depth = Math.max(0, this.#depth - 1);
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

export async function prepareOverlayFocus(): Promise<void> {
  try {
    await browserSuspendForOverlay();
    await getCurrentWindow().setFocus();
  } catch {
    // Not running inside Tauri (storybook / tests).
  }
}

import { describe, expect, it } from "bun:test";
import { onShellBlur, watchPageFocus, type PageFocusDeps } from "./pageFocus";

function deps(shown: boolean, focused: boolean | Error): PageFocusDeps & { dismissed: number } {
  const out = {
    dismissed: 0,
    browserShown: () => shown,
    windowFocused: () => (focused instanceof Error ? Promise.reject(focused) : Promise.resolve(focused)),
    dismiss: () => {
      out.dismissed += 1;
    },
  };
  return out;
}

describe("the shell losing focus to the review page", () => {
  it("closes the non-modal overlays when the window keeps focus and the page is shown", async () => {
    const page = deps(true, true);
    await onShellBlur(page);
    expect(page.dismissed).toBe(1);
  });

  it("leaves them open when another app took focus, the page is hidden, or the window cannot say", async () => {
    for (const other of [deps(true, false), deps(false, true), deps(true, new Error("no window"))]) {
      await onShellBlur(other);
      expect(other.dismissed).toBe(0);
    }
  });

  it("listens for the window's blur until stopped", async () => {
    const listeners = new Map<string, () => void>();
    const target = {
      addEventListener: (type: string, fn: () => void) => listeners.set(type, fn),
      removeEventListener: (type: string) => listeners.delete(type),
    } as unknown as Window;
    const page = deps(true, true);
    const stop = watchPageFocus(target, page);
    listeners.get("blur")?.();
    await Promise.resolve();
    await Promise.resolve();
    expect(page.dismissed).toBe(1);
    stop();
    expect(listeners.has("blur")).toBe(false);
  });
});

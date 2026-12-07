export interface WheelTarget {
  addEventListener(type: "wheel", fn: (e: WheelEvent) => void, opts: AddEventListenerOptions): void;
  removeEventListener(type: "wheel", fn: (e: WheelEvent) => void): void;
}

export function bindPanWheel(
  el: WheelTarget | null,
  panning: boolean,
  onWheel: (e: WheelEvent) => void,
): (() => void) | undefined {
  if (!el || !panning) return undefined;
  el.addEventListener("wheel", onWheel, { passive: false });
  return () => el.removeEventListener("wheel", onWheel);
}

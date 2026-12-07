export const DRAG_END_EVENTS = ["mouseup", "pointercancel", "blur"] as const;

export function bindDragEnd(target: EventTarget, onEnd: () => void): () => void {
  for (const type of DRAG_END_EVENTS) target.addEventListener(type, onEnd);
  return () => {
    for (const type of DRAG_END_EVENTS) target.removeEventListener(type, onEnd);
  };
}

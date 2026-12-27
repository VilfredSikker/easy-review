export const ANCHORED_MENU_WIDTH = 256;

const EDGE_GAP = 8;

export function anchoredMenuPosition(
  button: { right: number; bottom: number },
  viewportWidth: number,
): { top: number; left: number } {
  const maxLeft = viewportWidth - ANCHORED_MENU_WIDTH - EDGE_GAP;
  const left = Math.max(EDGE_GAP, Math.min(button.right - ANCHORED_MENU_WIDTH, maxLeft));
  return { top: button.bottom + 4, left };
}

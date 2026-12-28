export const TOOLTIP_DELAY_MS = 150;

type Rect = { left: number; top: number; bottom: number };
type Size = { width: number; height: number };

export function tooltipPosition(
  host: Rect,
  tip: Size,
  viewport: Size,
  gap = 6,
  margin = 8,
): { left: number; top: number } {
  const maxLeft = viewport.width - tip.width - margin;
  const left = Math.max(margin, Math.min(host.left, maxLeft));
  const below = host.bottom + gap;
  const fitsBelow = below + tip.height <= viewport.height - margin;
  const top = fitsBelow ? below : Math.max(margin, host.top - gap - tip.height);
  return { left, top };
}

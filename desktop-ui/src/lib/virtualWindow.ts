// ADR 0175
export interface VirtualWindow {
  start: number;
  end: number;
  paddingTop: number;
  paddingBottom: number;
}

const DEFAULT_OVERSCAN = 5;

export function windowFromScroll(
  totalItems: number,
  itemHeight: number,
  scrollTop: number,
  viewportHeight: number,
  overscan = DEFAULT_OVERSCAN,
): VirtualWindow {
  if (totalItems === 0) {
    return { start: 0, end: 0, paddingTop: 0, paddingBottom: 0 };
  }

  const clampedScroll = Math.max(0, scrollTop);

  const firstVisible = Math.floor(clampedScroll / itemHeight);
  const lastVisible = Math.ceil((clampedScroll + viewportHeight) / itemHeight);

  const start = Math.max(0, firstVisible - overscan);
  const end = Math.max(start, Math.min(totalItems, lastVisible + overscan));

  const paddingTop = start * itemHeight;
  const paddingBottom = (totalItems - end) * itemHeight;

  return { start, end, paddingTop, paddingBottom };
}

export interface WindowOverscan {
  overscan?: number;
  overscanPx?: number;
}

export function windowFromScrollVariable(
  cumulativeOffsets: number[],
  totalHeight: number,
  scrollTop: number,
  viewportHeight: number,
  { overscan = DEFAULT_OVERSCAN, overscanPx = 0 }: WindowOverscan = {},
): VirtualWindow {
  const rowCount = Math.max(0, cumulativeOffsets.length - 1);
  if (rowCount === 0) {
    return { start: 0, end: 0, paddingTop: 0, paddingBottom: 0 };
  }

  const clampedScroll = Math.max(0, scrollTop);

  const topEdge = Math.max(0, clampedScroll - overscanPx);
  const firstAtOrAfter = binarySearchLeft(cumulativeOffsets, topEdge);
  const firstVisible =
    firstAtOrAfter < cumulativeOffsets.length && cumulativeOffsets[firstAtOrAfter] === topEdge
      ? firstAtOrAfter
      : Math.max(0, firstAtOrAfter - 1);

  const visibleBottom = clampedScroll + viewportHeight + overscanPx;
  const lastVisibleExclusive = binarySearchLeft(cumulativeOffsets, visibleBottom);

  const start = Math.max(0, firstVisible - overscan);
  const end = Math.max(start, Math.min(rowCount, lastVisibleExclusive + overscan));

  const paddingTop = cumulativeOffsets[start];
  const paddingBottom = totalHeight - cumulativeOffsets[end];

  return { start, end, paddingTop, paddingBottom };
}

export interface EffectiveGeometry {
  cumulativeOffsets: number[];
  totalHeight: number;
  rowCount: number;
}

export function rowOffsetFromViewportY(
  clientY: number,
  containerTop: number,
  scrollTopPx: number,
  contentTopPx: number,
): number {
  return clientY - containerTop - contentTopPx + scrollTopPx;
}

export function rowOffsetFromContentTopY(clientY: number, contentTop: number): number {
  return clientY - contentTop;
}

export function filePathAtContentTop(
  geom: EffectiveGeometry,
  rows: ReadonlyArray<{ filePath?: string }>,
  scrollTopPx: number,
): string | null {
  const idx = rowIndexAtOffset(geom, scrollTopPx);
  if (idx < 0 || idx >= rows.length) return null;
  return rows[idx].filePath ?? null;
}

export function stickyFileHeaderOverlayHidden(
  headerTopPx: number,
  scrollTopPx: number,
  stickyHeaderPx: number,
): boolean {
  return (
    headerTopPx >= scrollTopPx - stickyHeaderPx && headerTopPx <= scrollTopPx
  );
}

export function fileHeaderInView(
  headerTopPx: number,
  scrollTopPx: number,
  viewportHeightPx: number,
  stickyHeaderPx: number,
): boolean {
  return (
    headerTopPx >= scrollTopPx + stickyHeaderPx &&
    headerTopPx < scrollTopPx + viewportHeightPx
  );
}

export function rowIndexAtOffset(geom: EffectiveGeometry, offsetPx: number): number {
  if (geom.rowCount === 0) return -1;
  if (offsetPx <= 0) return 0;
  if (offsetPx >= geom.totalHeight) return geom.rowCount - 1;
  const i = binarySearchLeft(geom.cumulativeOffsets, offsetPx);
  if (i < geom.cumulativeOffsets.length && geom.cumulativeOffsets[i] === offsetPx) {
    return Math.min(i, geom.rowCount - 1);
  }
  return Math.max(0, i - 1);
}

export function binarySearchLeft(arr: number[], target: number): number {
  let lo = 0;
  let hi = arr.length;
  while (lo < hi) {
    const mid = (lo + hi) >>> 1;
    if (arr[mid] < target) {
      lo = mid + 1;
    } else {
      hi = mid;
    }
  }
  return lo;
}

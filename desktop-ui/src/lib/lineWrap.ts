export const CODE_PREFIX_COLS = 2;

export const MIN_WRAP_COLS = 24;

export const MIN_CONTINUATION_COLS = 16;

const TAB_WIDTH = 8;

export function leadingWhitespaceChars(text: string): number {
  let n = 0;
  while (n < text.length && (text[n] === " " || text[n] === "\t")) n++;
  return n;
}

export function lineTotalCols(text: string): number {
  let col = CODE_PREFIX_COLS;
  for (let i = 0; i < text.length; i++) {
    col += text.charCodeAt(i) === 9 ? TAB_WIDTH - (col % TAB_WIDTH) : 1;
  }
  return col;
}

export function hangIndentCols(text: string, wrapCols: number | null): number {
  const raw = leadingWhitespaceChars(text) + CODE_PREFIX_COLS;
  if (wrapCols === null) return raw;
  return Math.max(0, Math.min(raw, wrapCols - MIN_CONTINUATION_COLS));
}

export function hangingIndentStyle(text: string, wrapCols: number | null): string {
  const cols = hangIndentCols(text, wrapCols);
  return `padding-left: calc(0.75rem + ${cols}ch); text-indent: -${cols}ch;`;
}

export const CELL_HPAD_PX = 24;

export function codeCellWidthPx(bandWidthPx: number, gutterPx: number, split: boolean): number {
  if (bandWidthPx <= 0) return 0;
  const cellW = split ? (bandWidthPx - 2 * gutterPx) / 2 : bandWidthPx - gutterPx;
  return Math.max(0, cellW - CELL_HPAD_PX);
}

export function wrapColsForWidth(cellWidthPx: number, charWPx: number): number | null {
  if (cellWidthPx <= 0 || charWPx <= 0) return null;
  return Math.max(MIN_WRAP_COLS, Math.floor(cellWidthPx / charWPx));
}

// ADR 0029
export const MAX_DRAWN_LINE_CHARS = 5_000;

export function isLongLine(text: string): boolean {
  return text.length > MAX_DRAWN_LINE_CHARS;
}

export function drawnText(text: string): string {
  return isLongLine(text) ? text.slice(0, MAX_DRAWN_LINE_CHARS) : text;
}

export function wrappedLineCount(text: string, wrapCols: number): number {
  const total = lineTotalCols(text);
  if (total <= wrapCols) return 1;
  const continuationCols = wrapCols - hangIndentCols(text, wrapCols);
  return 1 + Math.ceil((total - wrapCols) / continuationCols);
}

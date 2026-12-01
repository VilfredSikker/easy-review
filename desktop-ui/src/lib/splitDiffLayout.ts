import type { FileSnapshot } from "./types";

export const SPLIT_GUTTER_PX = 40;

export const SPLIT_ANNOTATION_TRAIL_PAD_PX = 8;

const GUTTER_PAD_PX = 8 + 6;
const FALLBACK_CHAR_PX = 8;

export function maxLineNumber(files: readonly FileSnapshot[]): number {
  let max = 0;
  for (const f of files) {
    for (const h of f.hunks) {
      max = Math.max(max, h.old_start + h.old_count - 1, h.new_start + h.new_count - 1);
    }
  }
  return max;
}

export function gutterWidthPx(maxLine: number, charWPx: number): number {
  const digits = String(Math.max(1, maxLine)).length;
  const charW = charWPx > 0 ? charWPx : FALLBACK_CHAR_PX;
  return Math.max(SPLIT_GUTTER_PX, Math.ceil(digits * charW + GUTTER_PAD_PX));
}

export const HIDDEN_GUTTER_PX = 16;

export function diffGutterPx(maxLine: number, charWPx: number, lineNumbers: boolean): number {
  return lineNumbers ? gutterWidthPx(maxLine, charWPx) : HIDDEN_GUTTER_PX;
}

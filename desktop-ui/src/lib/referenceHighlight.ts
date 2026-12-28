import type { RenderSegment } from "./mergeWordDiffWithSyntax";

export interface RefSegment extends RenderSegment {
  ref?: boolean;
}

const WORD_CHAR = /[A-Za-z0-9_$]/;

// ADR 0173
function isWordChar(ch: string | undefined): boolean {
  return ch !== undefined && WORD_CHAR.test(ch);
}

export function identifierAt(text: string, offset: number): string | null {
  if (text.length === 0 || offset < 0 || offset > text.length) return null;
  let i = offset;
  if (i >= text.length || !isWordChar(text[i])) {
    if (i > 0 && isWordChar(text[i - 1])) {
      i -= 1;
    } else {
      return null;
    }
  }
  let start = i;
  while (start > 0 && isWordChar(text[start - 1])) start--;
  let end = i + 1;
  while (end < text.length && isWordChar(text[end])) end++;
  const word = text.slice(start, end);
  if (!/[A-Za-z_$]/.test(word)) return null;
  return word;
}

export interface MatchOptions {
  wordBoundary: boolean;
  caseSensitive: boolean;
}

export const IDENTIFIER_MATCH_OPTIONS: MatchOptions = {
  wordBoundary: true,
  caseSensitive: true,
};

export function smartCaseSensitive(query: string): boolean {
  return /[A-Z]/.test(query);
}

export const SEARCH_PREFILL_MAX_LEN = 200;

export function searchPrefillFromSelection(
  raw: string,
  maxLen = SEARCH_PREFILL_MAX_LEN,
): string | null {
  const newline = raw.indexOf("\n");
  const firstLine = newline === -1 ? raw : raw.slice(0, newline);
  const trimmed = firstLine.trim();
  if (trimmed.length === 0 || trimmed.length > maxLen) return null;
  return trimmed;
}

export type IdentifierClickAction =
  | { kind: "noop" }
  | { kind: "clear" }
  | { kind: "set-query"; ident: string }
  | { kind: "toggle"; ident: string }
  | { kind: "open-popover"; ident: string };

// ADR 0173
export function identifierClickAction(
  ident: string | null,
  opts: { cmd: boolean; searchOpen: boolean },
): IdentifierClickAction {
  if (opts.cmd) {
    if (ident !== null) return { kind: "open-popover", ident };
    return opts.searchOpen ? { kind: "noop" } : { kind: "clear" };
  }
  if (opts.searchOpen) {
    return ident !== null ? { kind: "set-query", ident } : { kind: "noop" };
  }
  return ident !== null ? { kind: "toggle", ident } : { kind: "clear" };
}

export function findMatchRanges(
  text: string,
  query: string,
  opts: MatchOptions,
): Array<[number, number]> {
  const ranges: Array<[number, number]> = [];
  if (query.length === 0) return ranges;
  let haystack = text;
  let needle = query;
  if (!opts.caseSensitive) {
    const lower = text.toLowerCase();
    const lowercaseKeepsOffsets = lower.length === text.length;
    if (lowercaseKeepsOffsets) {
      haystack = lower;
      needle = query.toLowerCase();
    }
  }
  let from = 0;
  while (from <= haystack.length - needle.length) {
    const i = haystack.indexOf(needle, from);
    if (i === -1) break;
    const end = i + needle.length;
    if (!opts.wordBoundary) {
      ranges.push([i, end]);
      from = end;
      continue;
    }
    const boundaryBefore = i === 0 || !isWordChar(text[i - 1]);
    const boundaryAfter = end >= text.length || !isWordChar(text[end]);
    if (boundaryBefore && boundaryAfter) {
      ranges.push([i, end]);
      from = end;
    } else {
      from = i + 1;
    }
  }
  return ranges;
}

export function findIdentifierRanges(
  text: string,
  identifier: string,
): Array<[number, number]> {
  return findMatchRanges(text, identifier, IDENTIFIER_MATCH_OPTIONS);
}

export function splitSegmentsByIdentifier(
  segments: RenderSegment[],
  identifier: string,
  opts: MatchOptions = IDENTIFIER_MATCH_OPTIONS,
): RefSegment[] {
  const full = segments.map((s) => s.text).join("");
  const ranges = findMatchRanges(full, identifier, opts);
  if (ranges.length === 0) return segments;

  const out: RefSegment[] = [];
  let pos = 0;
  let ri = 0;
  for (const seg of segments) {
    const segEnd = pos + seg.text.length;
    let cursor = pos;
    while (cursor < segEnd) {
      while (ri < ranges.length && ranges[ri][1] <= cursor) ri++;
      const range = ri < ranges.length ? ranges[ri] : null;
      if (!range || range[0] >= segEnd) {
        out.push({ ...seg, text: full.slice(cursor, segEnd) });
        break;
      }
      const [rs, re] = range;
      if (rs > cursor) {
        out.push({ ...seg, text: full.slice(cursor, rs) });
        cursor = rs;
      }
      const sliceEnd = Math.min(re, segEnd);
      out.push({ ...seg, text: full.slice(cursor, sliceEnd), ref: true });
      cursor = sliceEnd;
    }
    pos = segEnd;
  }
  return out.filter((s) => s.text.length > 0);
}

export function caretTextOffset(e: MouseEvent, container: HTMLElement): number | null {
  const doc = document as Document & {
    caretRangeFromPoint?: (x: number, y: number) => Range | null;
    caretPositionFromPoint?: (
      x: number,
      y: number,
    ) => { offsetNode: Node; offset: number } | null;
  };

  const point = (() => {
    if (typeof doc.caretRangeFromPoint === "function") {
      const r = doc.caretRangeFromPoint(e.clientX, e.clientY);
      return r ? { node: r.startContainer, offset: r.startOffset } : null;
    }
    if (typeof doc.caretPositionFromPoint === "function") {
      const p = doc.caretPositionFromPoint(e.clientX, e.clientY);
      return p ? { node: p.offsetNode, offset: p.offset } : null;
    }
    return null;
  })();
  if (!point) return null;
  const { node, offset } = point;

  if (!container.contains(node)) return null;
  const range = document.createRange();
  range.setStart(container, 0);
  try {
    range.setEnd(node, offset);
  } catch {
    return null;
  }
  return range.toString().length;
}

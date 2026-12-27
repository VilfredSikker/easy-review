import type { HunkHighlight } from "./highlightCache";
import { isLongLine } from "./lineWrap";
import type { FileView, Line, SpanView } from "./pageTypes";
import type { HighlightWorkerRequest } from "./highlightWorker";

interface LineRef {
  hunkIdx: number;
  lineIdx: number;
}

interface HighlightSide {
  texts: string[];
  refs: LineRef[];
}

// ADR 0176
export function highlightableText(text: string): string {
  return isLongLine(text) ? "" : text;
}

export function highlightRequest(
  id: number,
  lines: string[],
  lang: string | null,
  themeName: string,
): HighlightWorkerRequest {
  return { kind: "highlight", id, lang, themeName, lines: lines.map(highlightableText) };
}

export function buildHighlightSides(file: FileView): {
  newSide: HighlightSide;
  oldSide: HighlightSide;
} {
  const newSide: HighlightSide = { texts: [], refs: [] };
  const oldSide: HighlightSide = { texts: [], refs: [] };

  for (let hunkIdx = 0; hunkIdx < file.hunks.length; hunkIdx++) {
    const hunk = file.hunks[hunkIdx];
    for (let lineIdx = 0; lineIdx < hunk.lines.length; lineIdx++) {
      const line = hunk.lines[lineIdx];
      if (line.kind === "fold") continue;
      const ref = { hunkIdx, lineIdx };
      const text = highlightableText(line.text);
      if (line.kind !== "del") {
        newSide.texts.push(text);
        newSide.refs.push(ref);
      }
      if (line.kind !== "add") {
        oldSide.texts.push(text);
        oldSide.refs.push(ref);
      }
    }
  }

  return { newSide, oldSide };
}

export function spansToHunksFromSides(
  file: FileView,
  newSide: HighlightSide,
  newSpans: SpanView[][],
  oldSide: HighlightSide,
  oldSpans: SpanView[][],
): HunkHighlight[] {
  const byLine = new Map<string, SpanView[]>();

  for (let i = 0; i < newSide.refs.length; i++) {
    const { hunkIdx, lineIdx } = newSide.refs[i];
    const line = file.hunks[hunkIdx].lines[lineIdx];
    if (line.kind !== "del") {
      byLine.set(`${hunkIdx}:${lineIdx}`, newSpans[i] ?? []);
    }
  }

  for (let i = 0; i < oldSide.refs.length; i++) {
    const { hunkIdx, lineIdx } = oldSide.refs[i];
    const line = file.hunks[hunkIdx].lines[lineIdx];
    if (line.kind === "del") {
      byLine.set(`${hunkIdx}:${lineIdx}`, oldSpans[i] ?? []);
    }
  }

  return file.hunks.map((hunk, hunk_index) => ({
    hunk_index,
    lines: hunk.lines.map((line, lineIdx) => {
      if (line.kind === "fold") return [] as SpanView[];
      return byLine.get(`${hunk_index}:${lineIdx}`) ?? [];
    }),
  }));
}

export function hasColoredSyntaxSpans(spans: SpanView[] | undefined): boolean {
  return spans?.some((s) => s.color) ?? false;
}

export function lineNeedsSyntaxSpans(line: Line): boolean {
  if (line.kind === "fold") return false;
  return !hasColoredSyntaxSpans(line.spans);
}

export function fileNeedsSyntaxSpans(file: FileView): boolean {
  for (const hunk of file.hunks) {
    for (const line of hunk.lines) {
      if (lineNeedsSyntaxSpans(line)) return true;
    }
  }
  return false;
}

export function fileHasColoredSpans(file: FileView): boolean {
  for (const hunk of file.hunks) {
    for (const line of hunk.lines) {
      if (line.kind === "fold") continue;
      if (hasColoredSyntaxSpans(line.spans)) return true;
    }
  }
  return false;
}

export function fileHasDeletions(file: FileView): boolean {
  for (const hunk of file.hunks) {
    for (const line of hunk.lines) {
      if (line.kind === "del") return true;
    }
  }
  return false;
}

export function syntaxSpansEqual(
  a: SpanView[] | undefined,
  b: SpanView[] | undefined,
): boolean {
  if (a === b) return true;
  if (!a || !b || a.length !== b.length) return false;
  for (let i = 0; i < a.length; i++) {
    if (a[i].text !== b[i].text || a[i].color !== b[i].color) return false;
  }
  return true;
}

export function cacheWouldImproveFile(file: FileView, hunks: HunkHighlight[]): boolean {
  for (const hh of hunks) {
    const hunk = file.hunks[hh.hunk_index];
    if (!hunk) continue;
    for (let lineIdx = 0; lineIdx < hunk.lines.length; lineIdx++) {
      const line = hunk.lines[lineIdx];
      const nextSpans = hh.lines[lineIdx];
      if (!hasColoredSyntaxSpans(nextSpans)) continue;
      if (!hasColoredSyntaxSpans(line.spans) || !syntaxSpansEqual(line.spans, nextSpans)) {
        return true;
      }
    }
  }
  return false;
}

export function withHunkSpansIfChanged(file: FileView, hunks: HunkHighlight[]): FileView | null {
  const spansByHunkIdx = new Map<number, SpanView[][]>();
  for (const hh of hunks) spansByHunkIdx.set(hh.hunk_index, hh.lines);

  let any = false;
  const newHunks = file.hunks.map((hunk, hIdx) => {
    const spans = spansByHunkIdx.get(hIdx);
    if (!spans) return hunk;

    let hunkChanged = false;
    const newLines = hunk.lines.map((line, lIdx) => {
      const nextSpans = spans[lIdx];
      if (!hasColoredSyntaxSpans(nextSpans)) return line;
      if (syntaxSpansEqual(line.spans, nextSpans)) return line;
      hunkChanged = true;
      return { ...line, spans: nextSpans };
    });

    if (!hunkChanged) return hunk;
    any = true;
    return { ...hunk, lines: newLines };
  });

  if (!any) return null;
  return { ...file, hunks: newHunks };
}

export function shouldSkipHighlightApply(
  file: FileView,
  spanKeyAlreadyApplied: boolean,
): boolean {
  return spanKeyAlreadyApplied && !fileNeedsSyntaxSpans(file);
}

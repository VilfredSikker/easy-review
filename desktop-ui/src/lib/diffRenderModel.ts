import { computeUnifiedPairs, splitRowsFor, unifiedPairsFor, type UnifiedPair } from "$lib/hunkPairing";
import {
  expandedLinesKey,
  isLineExpanded,
  NO_EXPANDED_LINES,
  splitLineKey,
  type ExpandedLineMap,
} from "$lib/expandedLines";
import { drawnText, isLongLine, lineTotalCols, wrappedLineCount } from "$lib/lineWrap";
import type { FileKind, FileView, FlatFinding, HunkView, Line, ThreadView } from "$lib/pageTypes";
import { imagePreviewKey, isImagePreview } from "$lib/imagePreview";
import type { PillarHeaderSpec } from "$lib/tourModel";
import type { SplitRow } from "$lib/splitRows";
import { profileStart } from "$lib/perf/span";

export { computeUnifiedPairs, type UnifiedPair };
import {
  fallbackFindings,
  fallbackThreadsForHunk,
  findingsForLine,
  findingsForSplitRow,
  hunkLevelFindings,
  threadReviewSide,
  threadsForLine,
  type AnnotationIndex,
  type CommentVisibility,
  type HunkQuery,
} from "$lib/diffAnnotations";

export type FlatRow =
  | { type: "hunk-header"; hunkIdx: number; height: number }
  | { type: "content"; hunkIdx: number; rowIdx: number; height: number };

export interface FileRenderModel {
  cacheKey: string;
  unifiedPairsByHunk: UnifiedPair[][];
  splitRowsByHunk: SplitRow[][];
  flatRows: FlatRow[];
  cumulativeOffsets: number[];
  totalHeight: number;
  hunkContentStartOffsets: number[];
  splitHunkContentStartOffsets: number[];
}

export const LINE_HEIGHT = 24;
export const HUNK_HEADER_HEIGHT = 22;
export const FILE_HEADER_HEIGHT = 40;
export const COMPACTED_STUB_HEIGHT = 44;
export const NO_CHANGES_HEIGHT = 44;
export const DOCUMENT_PREVIEW_HEIGHT = 120;
/** The image row renders at exactly this height in every state. */
export const IMAGE_PREVIEW_HEIGHT = 300;
/** Eyebrow, title and padding of a pillar header, before its narrative. */
export const PILLAR_HEADER_BASE_HEIGHT = 108;
/** Narrative line height and the characters one line holds, for the first
 *  estimate only: the row is measured once drawn. */
const PILLAR_NARRATIVE_LINE_PX = 22;
const PILLAR_NARRATIVE_COLS = 100;

export function estimatePillarHeaderHeight(narrativeMarkdown: string): number {
  const text = narrativeMarkdown.trim();
  if (!text) return PILLAR_HEADER_BASE_HEIGHT;
  let lines = 0;
  for (const para of text.split(/\n\s*\n/)) {
    lines += Math.max(1, Math.ceil(para.length / PILLAR_NARRATIVE_COLS));
  }
  return PILLAR_HEADER_BASE_HEIGHT + lines * PILLAR_NARRATIVE_LINE_PX + 12;
}

const LEGACY_CACHE_LIMIT = 100;
const _legacyCache = new Map<string, FileRenderModel>();

export function getFileRenderModel(file: FileView): FileRenderModel {
  const key = `${file.path}::${file.cache_key}`;
  const cached = _legacyCache.get(key);
  if (cached) return cached;

  const unifiedPairsByHunk: UnifiedPair[][] = file.hunks.map(unifiedPairsFor);
  const splitRowsByHunk: SplitRow[][] = file.hunks.map(splitRowsFor);

  const flatRows: FlatRow[] = [];
  const heights: number[] = [];

  for (let hunkIdx = 0; hunkIdx < file.hunks.length; hunkIdx++) {
    flatRows.push({ type: "hunk-header", hunkIdx, height: HUNK_HEADER_HEIGHT });
    heights.push(HUNK_HEADER_HEIGHT);
    const pairs = unifiedPairsByHunk[hunkIdx];
    for (let rowIdx = 0; rowIdx < pairs.length; rowIdx++) {
      flatRows.push({ type: "content", hunkIdx, rowIdx, height: LINE_HEIGHT });
      heights.push(LINE_HEIGHT);
    }
  }

  const cumulativeOffsets = new Array<number>(heights.length + 1);
  cumulativeOffsets[0] = 0;
  for (let i = 0; i < heights.length; i++) {
    cumulativeOffsets[i + 1] = cumulativeOffsets[i] + heights[i];
  }
  const totalHeight = cumulativeOffsets[heights.length];

  const hunkContentStartOffsets: number[] = [];
  let unifiedOffset = 0;
  for (let i = 0; i < file.hunks.length; i++) {
    unifiedOffset += HUNK_HEADER_HEIGHT;
    hunkContentStartOffsets.push(unifiedOffset);
    unifiedOffset += unifiedPairsByHunk[i].length * LINE_HEIGHT;
  }

  const splitHunkContentStartOffsets: number[] = [];
  let splitOffset = 0;
  for (let i = 0; i < file.hunks.length; i++) {
    splitOffset += HUNK_HEADER_HEIGHT;
    splitHunkContentStartOffsets.push(splitOffset);
    splitOffset += splitRowsByHunk[i].length * LINE_HEIGHT;
  }

  if (_legacyCache.size >= LEGACY_CACHE_LIMIT) {
    const firstKey = _legacyCache.keys().next().value;
    if (firstKey !== undefined) _legacyCache.delete(firstKey);
  }
  const model: FileRenderModel = {
    cacheKey: file.cache_key,
    unifiedPairsByHunk,
    splitRowsByHunk,
    flatRows,
    cumulativeOffsets,
    totalHeight,
    hunkContentStartOffsets,
    splitHunkContentStartOffsets,
  };
  _legacyCache.set(key, model);
  return model;
}

export type CrossFileFlatRow =
  | {
      /** Opens a Tour pillar: eyebrow, title and narrative. It belongs to no
       *  file, so `filePath` is empty. Reviewed counts are read live by the
       *  row, never stored here, so ticking a file keeps the model cached. */
      type: "pillar-header";
      filePath: "";
      pillarId: string;
      index: number;
      total: number;
      title: string;
      narrativeMarkdown: string;
      height: number;
      identity: string;
    }
  | {
      type: "document-preview";
      filePath: string;
      height: number;
      identity: string;
    }
  | {
      type: "image-preview";
      filePath: string;
      height: number;
      identity: string;
    }
  | {
      type: "file-header";
      filePath: string;
      sourceIndex: number;
      height: number;
      identity: string;
      additions: number;
      deletions: number;
      /** Rename/copy source. Part of the row, never of reviewed state, so
       *  toggling reviewed stays a block-cache hit (ADR 0013). */
      oldPath: string | null;
      similarity: number | null;
      kind: FileKind | null;
      isNew: boolean;
    }
  | {
      type: "hunk-header";
      filePath: string;
      hunkIdx: number;
      header: string;
      height: number;
      identity: string;
    }
  | {
      type: "content-unified";
      filePath: string;
      hunkIdx: number;
      lineIdx: number;
      height: number;
      identity: string;
    }
  | {
      type: "content-fold";
      filePath: string;
      hunkIdx: number;
      lineIdx: number;
      label: string;
      height: number;
      identity: string;
    }
  | {
      type: "content-split";
      filePath: string;
      hunkIdx: number;
      splitRowIdx: number;
      height: number;
      identity: string;
    }
  | {
      type: "compacted-stub";
      filePath: string;
      sourceIndex: number;
      height: number;
      identity: string;
    }
  | {
      type: "lazy-stub";
      filePath: string;
      sourceIndex: number;
      height: number;
      identity: string;
    }
  | {
      type: "no-changes";
      filePath: string;
      sourceIndex: number;
      height: number;
      identity: string;
      /** Pure rename (no content change) — render the compact renamed row */
      renamed: boolean;
      oldPath: string | null;
      similarity: number | null;
    }
  | {
      type: "inline-thread";
      filePath: string;
      hunkIdx: number;
      threadId: string;
      side: "unified" | "split";
      height: number;
      identity: string;
    }
  | {
      type: "inline-finding";
      filePath: string;
      hunkIdx: number;
      findingId: string;
      side: "unified" | "split";
      height: number;
      identity: string;
    }
  | {
      type: "fallback-thread";
      filePath: string;
      hunkIdx: number;
      threadId: string;
      side: "unified" | "split";
      height: number;
      identity: string;
    }
  | {
      type: "fallback-finding";
      filePath: string;
      hunkIdx: number;
      findingId: string;
      side: "unified" | "split";
      height: number;
      identity: string;
    };

/** Side a line belongs to: removed lines read against the old file, everything
 *  else (added, context, fold) against the new one. */
export function unifiedLineSide(line: Line): "old" | "new" {
  return line.kind === "del" ? "old" : "new";
}

/**
 * Line number the flat row at this position presents on `side`, or null when
 * the row carries no line on that side — headers, annotation cards, the other
 * half of a modify pair, or an unknown (`null`) side.
 *
 * Drag-select and the comment composer's anchor scan both go through here, so
 * they cannot disagree about which row owns a selected line.
 */
export function rowLineOnSide(
  row: CrossFileFlatRow,
  file: FileView,
  splitRowsByHunk: SplitRow[][] | undefined,
  side: "old" | "new" | null,
): number | null {
  if (row.type === "content-unified") {
    const line = file.hunks[row.hunkIdx]?.lines[row.lineIdx];
    if (!line || unifiedLineSide(line) !== side) return null;
    return lineNumOf(line);
  }
  if (row.type === "content-split") {
    if (side === null) return null;
    const splitRow = splitRowsByHunk?.[row.hunkIdx]?.[row.splitRowIdx];
    const active = side === "old" ? splitRow?.left : splitRow?.right;
    return active ? lineNumOf(active) : null;
  }
  return null;
}

/** Widest rendered line (in ch, marker prefix included) per diff side — sizes
 *  the in-panel horizontal scroll range when word wrap is off. */
export interface MaxLineCols {
  /** Widest line overall (unified view's single panel). */
  all: number;
  /** Widest del/context line (split view left panel). */
  left: number;
  /** Widest add/context line (split view right panel). */
  right: number;
}

export interface FileBlock {
  filePath: string;
  modelKey: string;
  rows: CrossFileFlatRow[];
  cumulativeOffsets: number[];
  totalHeight: number;
  unifiedPairsByHunk: UnifiedPair[][];
  splitRowsByHunk: SplitRow[][];
  maxCols: MaxLineCols;
}

export interface RenderModelInputs {
  file: FileView;
  viewMode: "unified" | "split";
  mode: string;
  annotationIndex: AnnotationIndex;
  commentVisibility: CommentVisibility;
  /** Column capacity of a code cell when word wrap is on; null = no wrapping
   *  (all content rows are one LINE_HEIGHT tall). */
  wrapCols?: number | null;
  previewPaths?: ReadonlySet<string>;
  /** Document files shown side by side: raw unified rows in the left half. */
  sidePaths?: ReadonlySet<string>;
  sideWrapCols?: number | null;
  expandedLines?: ExpandedLineMap;
}

export function estimateLazyStubHeight(file: FileView): number {
  if (file.hunks.length === 0) {
    const lineCount = (file.additions ?? 0) + (file.deletions ?? 0);
    if (lineCount === 0) return 60;
    return HUNK_HEADER_HEIGHT + lineCount * LINE_HEIGHT;
  }
  let total = 0;
  for (const hunk of file.hunks) {
    total += HUNK_HEADER_HEIGHT + hunk.lines.length * LINE_HEIGHT;
  }
  return total;
}

/** Max scroll height for annotation body text (matches `.annotation-body-scroll`). */
const ANNOTATION_BODY_MAX_PX = 192;

export function estimateThreadHeight(thread: ThreadView, bodyCols = 80): number {
  const cols = bodyCols > 0 ? bodyCols : 80;
  let h = 48;
  const messages: Array<{ body_markdown: string }> = [thread.root, ...thread.replies];
  for (const m of messages) {
    const body = m.body_markdown ?? "";
    const bodyH = Math.min(ANNOTATION_BODY_MAX_PX, Math.ceil(body.length / cols) * 20);
    h += 24 + bodyH + 12;
  }
  // composer_open not present on ThreadView — composer state lives outside the model.
  // promoted_to !== null means promoted to a GitHub comment → "Promoted" badge in place of reply footer.
  if (thread.promoted_to !== null && thread.promoted_to !== undefined) {
    h += 20;
  } else {
    h += 32;
  }
  return h;
}

export function estimateFindingHeight(finding: FlatFinding, bodyCols = 80): number {
  const cols = bodyCols > 0 ? bodyCols : 80;
  const title = finding.title ?? "";
  const body = finding.message_markdown ?? "";
  const textH = Math.min(
    ANNOTATION_BODY_MAX_PX,
    Math.ceil((title.length + body.length) / cols) * 20,
  );
  return 48 + textH + 24;
}

function annotationBodyCols(wrapCols: number | null, viewMode: "unified" | "split"): number {
  if (wrapCols != null && wrapCols > 0) return wrapCols;
  return viewMode === "split" ? 40 : 80;
}

function lineNumOf(line: Line): number | null {
  return line.new_num ?? line.old_num;
}

function visBits(v: CommentVisibility): number {
  return (
    (v.hideAll ? 1 : 0) |
    (v.hideResolved ? 2 : 0) |
    (v.hideOutdated ? 4 : 0) |
    (v.hideComments ? 8 : 0) |
    (v.hideFindings ? 16 : 0) |
    (v.hideQuestions ? 32 : 0) |
    (v.hideNotes ? 64 : 0)
  );
}

/** Threads whose review side matches this diff line (LEFT↔old_num, RIGHT↔new_num). */
function threadsForDiffLine(q: HunkQuery, line: Line): ThreadView[] {
  const out: ThreadView[] = [];
  const seen = new Set<string>();
  const take = (num: number | null, side: "old" | "new") => {
    if (num === null) return;
    for (const t of threadsForLine(q, num, side)) {
      if (seen.has(t.id)) continue;
      seen.add(t.id);
      out.push(t);
    }
  };
  take(line.old_num, "old");
  take(line.new_num, "new");
  return out;
}

/** Line count for cache invalidation when hunks grow (lazy load, poll refresh). */
export function diffLineCount(file: FileView): number {
  let n = 0;
  for (const hunk of file.hunks) {
    n += hunk.lines.length;
  }
  return n;
}

/** Fingerprint for cross-file model cache — busts when any file diff changes. */
export function filesRenderFingerprint(files: FileView[]): string {
  return files
    .map((f) => `${f.path}:${f.cache_key}:${diffLineCount(f)}:${f.is_lazy_stub ? 1 : 0}`)
    .join("|");
}

// Per-file block cache keyed by path (NOT by FileView object identity —
// every poll deserializes fresh objects, so a WeakMap key would miss on every
// snapshot and rebuild all blocks whenever any one file changed). The inner
// modelKey carries the content hash + render inputs, so a stale entry can
// never be returned; pruned against the current file list in
// getCrossFileModel.
const _blockCache = new Map<string, Map<string, FileBlock>>();
const BLOCK_CACHE_PER_PATH = 3;

const RECENT_FILE_LISTS = 4;
const _recentFileLists: { id: string; paths: Set<string> }[] = [];

function pruneBlockCache(files: FileView[]): void {
  const paths = files.map((f) => f.path);
  const id = paths.join("\n");
  const at = _recentFileLists.findIndex((list) => list.id === id);
  if (at >= 0) _recentFileLists.splice(at, 1);
  _recentFileLists.unshift({ id, paths: new Set(paths) });
  _recentFileLists.length = Math.min(_recentFileLists.length, RECENT_FILE_LISTS);
  if (_blockCache.size <= files.length) return;
  for (const path of _blockCache.keys()) {
    if (!_recentFileLists.some((list) => list.paths.has(path))) _blockCache.delete(path);
  }
}

function computeMaxCols(file: FileView): MaxLineCols {
  let all = 0;
  let left = 0;
  let right = 0;
  for (const hunk of file.hunks) {
    for (const line of hunk.lines) {
      if (line.kind === "fold") continue;
      const cols = lineTotalCols(line.text);
      if (cols > all) all = cols;
      if (line.kind !== "add" && cols > left) left = cols;
      if (line.kind !== "del" && cols > right) right = cols;
    }
  }
  return { all, left, right };
}

function contentRowHeight(text: string, wrapCols: number | null, expanded: boolean): number {
  if (wrapCols === null) return LINE_HEIGHT;
  if (expanded) return wrappedLineCount(text, wrapCols) * LINE_HEIGHT;
  return (wrappedLineCount(drawnText(text), wrapCols) + (isLongLine(text) ? 1 : 0)) * LINE_HEIGHT;
}

/** Fingerprint of inline threads + findings that belong to one file.
 *  Used in the per-file block cache key so adding a comment on file A does
 *  not rebuild file B (the global `annotationIndex.version` would). */
export function fileAnnotationFingerprint(
  file: FileView,
  annotationIndex: AnnotationIndex,
): number {
  let h = 17;
  for (const hunk of file.hunks) {
    h = (h * 31 + hunk.threads.length) | 0;
    for (const t of hunk.threads) {
      h = (h * 31 + hashStr(t.id) + hashStr(t.root.body_markdown) + hashStr(t.side ?? "") + t.line + (t.line_end ?? 0) + (t.resolved ? 1 : 0) + (t.stale ? 2 : 0) + t.replies.length) | 0;
      for (const r of t.replies) h = (h * 31 + hashStr(r.body_markdown)) | 0;
    }
  }
  for (const f of annotationIndex.findingMap.values()) {
    if (f.file !== file.path) continue;
    h = (h * 31 + hashStr(f.id) + (f.thread_id ? hashStr(f.thread_id) : 0) +
      (f.arbiter_verdict ? hashStr(f.arbiter_verdict) : 0) +
      hashStr(`${f.line}:${f.hunk_index}`)) | 0;
  }
  return h;
}

function hashStr(s: string): number {
  let h = 5381;
  for (let i = 0; i < s.length; i++) {
    h = ((h * 33) ^ s.charCodeAt(i)) | 0;
  }
  return h;
}

function stubRow(file: FileView): CrossFileFlatRow | null {
  if (file.is_lazy_stub === true) {
    return {
      type: "lazy-stub",
      filePath: file.path,
      sourceIndex: file.source_index,
      height: estimateLazyStubHeight(file),
      identity: `lazy:${file.path}`,
    };
  }
  if (file.compacted === true) {
    return {
      type: "compacted-stub",
      filePath: file.path,
      sourceIndex: file.source_index,
      height: COMPACTED_STUB_HEIGHT,
      identity: `compact:${file.path}`,
    };
  }
  if (file.hunks.length === 0) {
    return {
      type: "no-changes",
      filePath: file.path,
      sourceIndex: file.source_index,
      height: NO_CHANGES_HEIGHT,
      identity: `nochanges:${file.path}`,
      renamed: file.status === "renamed",
      oldPath: file.old_path ?? null,
      similarity: file.similarity ?? null,
    };
  }
  return null;
}

/** What the file header shows beyond path and counts. Keyed into the block
 *  cache so a rename or kind change rebuilds the header; `reviewed` stays out. */
function headerIdentity(file: FileView) {
  return {
    oldPath: file.old_path ?? null,
    similarity: file.similarity ?? null,
    kind: file.kind ?? null,
    isNew: file.status === "added",
  };
}

interface HunkBuild {
  rows: CrossFileFlatRow[];
  filePath: string;
  hunkIdx: number;
  side: "unified" | "split";
  bodyCols: number;
  wrapCols: number | null;
  expandedLines: ExpandedLineMap;
  /** Shared across the file's hunks so a thread renders once per file. */
  placedThreadIds: Set<string>;
  renderedLineNums: Set<number>;
  newNums: ReadonlySet<number | null>;
  q: HunkQuery;
}

function pushFindingRow(
  b: HunkBuild,
  f: FlatFinding,
  type: "inline-finding" | "fallback-finding",
  idPrefix: "if" | "ff",
): void {
  b.rows.push({
    type,
    filePath: b.filePath,
    hunkIdx: b.hunkIdx,
    findingId: f.id,
    side: b.side,
    height: estimateFindingHeight(f, b.bodyCols),
    identity: `${idPrefix}:${f.id}`,
  });
}

function pushThreadRows(
  b: HunkBuild,
  threads: ThreadView[],
  type: "inline-thread" | "fallback-thread",
  idPrefix: "it" | "ft",
): void {
  for (const t of threads) {
    if (b.placedThreadIds.has(t.id)) continue;
    b.placedThreadIds.add(t.id);
    b.rows.push({
      type,
      filePath: b.filePath,
      hunkIdx: b.hunkIdx,
      threadId: t.id,
      side: b.side,
      height: estimateThreadHeight(t, b.bodyCols),
      identity: `${idPrefix}:${t.id}`,
    });
  }
}

function pushUnifiedLine(b: HunkBuild, line: Line, lineIdx: number): void {
  if (line.kind === "fold") {
    b.rows.push({
      type: "content-fold",
      filePath: b.filePath,
      hunkIdx: b.hunkIdx,
      lineIdx,
      label: line.text || "··· folded lines ···",
      height: LINE_HEIGHT,
      identity: `cf:${b.filePath}:${b.hunkIdx}:${lineIdx}`,
    });
    return;
  }
  const identity = `cu:${b.filePath}:${b.hunkIdx}:${lineIdx}`;
  b.rows.push({
    type: "content-unified",
    filePath: b.filePath,
    hunkIdx: b.hunkIdx,
    lineIdx,
    height: contentRowHeight(line.text, b.wrapCols, isLineExpanded(b.expandedLines, identity, line.text)),
    identity,
  });
  if (line.old_num !== null) b.renderedLineNums.add(line.old_num);
  if (line.new_num !== null) b.renderedLineNums.add(line.new_num);
  const ln = lineNumOf(line);
  if (ln === null) return;

  const skipDel = line.kind === "del" && b.newNums.has(ln);
  for (const f of findingsForLine(b.q, ln, skipDel)) {
    pushFindingRow(b, f, "inline-finding", "if");
  }
  const threads = threadsForDiffLine(b.q, line).filter((t) => {
    if (threadReviewSide(t) === "old") return true;
    return !(line.kind === "del" && b.newNums.has(t.line));
  });
  pushThreadRows(b, threads, "inline-thread", "it");
}

/** Threads on one split row, deduped across sides; right side first (matches
 *  findingsForSplitRow). */
function splitRowThreads(
  q: HunkQuery,
  rightNew: number | null,
  leftOld: number | null,
): ThreadView[] {
  const seenThreads = new Set<string>();
  const collected: ThreadView[] = [];
  for (const [ln, rowSide] of [
    [rightNew, "new"],
    [leftOld, "old"],
  ] as const) {
    if (ln === null) continue;
    for (const t of threadsForLine(q, ln, rowSide)) {
      if (seenThreads.has(t.id)) continue;
      seenThreads.add(t.id);
      collected.push(t);
    }
  }
  return collected;
}

function sideHeight(b: HunkBuild, line: Line | null | undefined, lineKey: string): number {
  if (!line) return LINE_HEIGHT;
  return contentRowHeight(line.text, b.wrapCols, isLineExpanded(b.expandedLines, lineKey, line.text));
}

function pushSplitRow(b: HunkBuild, r: SplitRow, splitRowIdx: number): void {
  const identity = `cs:${b.filePath}:${b.hunkIdx}:${splitRowIdx}`;
  b.rows.push({
    type: "content-split",
    filePath: b.filePath,
    hunkIdx: b.hunkIdx,
    splitRowIdx,
    height: Math.max(
      sideHeight(b, r.left, splitLineKey(identity, "old")),
      sideHeight(b, r.right, splitLineKey(identity, "new")),
    ),
    identity,
  });
  const leftOld = r.left?.old_num ?? null;
  const rightNew = r.right?.new_num ?? null;
  const leftLn = r.left ? lineNumOf(r.left) : null;
  const rightLn = r.right ? lineNumOf(r.right) : null;
  if (leftOld !== null) b.renderedLineNums.add(leftOld);
  if (rightNew !== null) b.renderedLineNums.add(rightNew);
  if (leftLn !== null) b.renderedLineNums.add(leftLn);
  if (rightLn !== null) b.renderedLineNums.add(rightLn);

  for (const f of findingsForSplitRow(b.q, leftLn, rightLn)) {
    pushFindingRow(b, f, "inline-finding", "if");
  }
  pushThreadRows(b, splitRowThreads(b.q, rightNew, leftOld), "inline-thread", "it");
}

function pushHunkFallbacks(b: HunkBuild, hunk: HunkView): void {
  const seenFindingIds = new Set<string>();
  for (const list of [
    hunkLevelFindings(b.q.idx, b.filePath, b.hunkIdx, hunk, b.q.mode),
    fallbackFindings(b.q, hunk),
  ]) {
    for (const f of list) {
      if (seenFindingIds.has(f.id)) continue;
      seenFindingIds.add(f.id);
      pushFindingRow(b, f, "fallback-finding", "ff");
    }
  }
  pushThreadRows(b, fallbackThreadsForHunk(b.q, b.renderedLineNums), "fallback-thread", "ft");
}

function documentPreviewKey(file: FileView, previewPaths?: ReadonlySet<string>): string | null {
  return previewPaths?.has(file.path) ? file.preview_key ?? file.cache_key : null;
}

/** Side by side reads raw rows top to bottom beside the rendered document, so
 *  it is always unified, at the width of its half. */
function fileLayout(input: RenderModelInputs) {
  const sideBySide = input.sidePaths?.has(input.file.path) ?? false;
  return {
    sideBySide,
    viewMode: sideBySide ? "unified" as const : input.viewMode,
    wrapCols: (sideBySide ? input.sideWrapCols : input.wrapCols) ?? null,
  };
}

/** The row that opens a file's body after its header, and whether the hunk
 *  rows follow it. A binary image has no hunks, so the image stands in for
 *  "No changes"; an SVG keeps its text hunks below the image. */
function leadRow(
  file: FileView,
  previewKey: string | null,
  imageKey: string | null,
): { row: CrossFileFlatRow | null; hunks: boolean } {
  if (previewKey !== null) {
    return {
      row: {
        type: "document-preview",
        filePath: file.path,
        height: DOCUMENT_PREVIEW_HEIGHT,
        identity: `dp:${file.path}:${previewKey}`,
      },
      hunks: false,
    };
  }
  const stub = stubRow(file);
  if (stub && stub.type !== "no-changes") return { row: stub, hunks: false };
  if (imageKey !== null) {
    return {
      row: {
        type: "image-preview",
        filePath: file.path,
        height: IMAGE_PREVIEW_HEIGHT,
        identity: `img:${file.path}:${imageKey}`,
      },
      hunks: true,
    };
  }
  return { row: stub, hunks: stub === null };
}

/** Keep escalations visible even when no rendered hunk owns their anchor. */
function pushUnplacedEscalations(
  rows: CrossFileFlatRow[],
  filePath: string,
  annotationIndex: AnnotationIndex,
  viewMode: "unified" | "split",
  bodyCols: number,
): void {
  const placedFindings = new Set(rows.flatMap((row) =>
    row.type === "inline-finding" || row.type === "fallback-finding" ? [row.findingId] : []));
  for (const finding of annotationIndex.findingMap.values()) {
    if (finding.file !== filePath || finding.arbiter_verdict !== "escalated" || placedFindings.has(finding.id)) continue;
    rows.push({
      type: "fallback-finding",
      filePath,
      hunkIdx: 0,
      findingId: finding.id,
      side: viewMode === "split" ? "split" : "unified",
      height: estimateFindingHeight(finding, bodyCols),
      identity: `ff:${finding.id}`,
    });
    placedFindings.add(finding.id);
  }
}

// ADR 0050
function findingPlacement(file: FileView, annotationIndex: AnnotationIndex, mode: string): string {
  if (!annotationIndex.findingFiles.has(file.path)) return "f";
  return mode === "branch" ? "fb" : "fo";
}

export function getFileBlock(input: RenderModelInputs): FileBlock {
  const { file, mode, annotationIndex, commentVisibility, expandedLines = NO_EXPANDED_LINES } = input;
  const { sideBySide, viewMode, wrapCols } = fileLayout(input);
  const bodyCols = annotationBodyCols(wrapCols, viewMode);
  const annFp = fileAnnotationFingerprint(file, annotationIndex);
  const previewKey = documentPreviewKey(file, input.previewPaths);
  const preview = previewKey !== null;
  const imageKey = imagePreviewKey(file);
  const modelKey = `${viewMode}|${annFp}|${findingPlacement(file, annotationIndex, mode)}|${visBits(commentVisibility)}|${file.cache_key}|x${file.source_index}|${diffLineCount(file)}|${file.is_lazy_stub ? 1 : 0}|${file.compacted ? 1 : 0}|w${wrapCols ?? 0}|p${JSON.stringify(previewKey)}|i${JSON.stringify(imageKey)}|s${sideBySide ? 1 : 0}|h${JSON.stringify(headerIdentity(file))}|e${expandedLinesKey(expandedLines, file.path)}`;

  let perFile = _blockCache.get(file.path);
  if (!perFile) {
    perFile = new Map<string, FileBlock>();
    _blockCache.set(file.path, perFile);
  }
  const cached = perFile.get(modelKey);
  if (cached) return cached;

  const unifiedPairsByHunk: UnifiedPair[][] = file.hunks.map(unifiedPairsFor);
  const splitRowsByHunk: SplitRow[][] = file.hunks.map(splitRowsFor);

  const rows: CrossFileFlatRow[] = [];

  rows.push({
    type: "file-header",
    filePath: file.path,
    sourceIndex: file.source_index,
    height: FILE_HEADER_HEIGHT,
    identity: `fh:${file.path}`,
    additions: file.additions,
    deletions: file.deletions,
    ...headerIdentity(file),
  });

  const lead = leadRow(file, previewKey, imageKey);
  if (lead.row) rows.push(lead.row);
  if (lead.hunks) {
    const placedThreadIds = new Set<string>();
    const side: "unified" | "split" = viewMode === "split" ? "split" : "unified";
    for (let hunkIdx = 0; hunkIdx < file.hunks.length; hunkIdx++) {
      const hunk = file.hunks[hunkIdx];
      rows.push({
        type: "hunk-header",
        filePath: file.path,
        hunkIdx,
        header: hunk.header,
        height: HUNK_HEADER_HEIGHT,
        identity: `hh:${file.path}:${hunkIdx}`,
      });

      const b: HunkBuild = {
        rows,
        filePath: file.path,
        hunkIdx,
        side,
        bodyCols,
        wrapCols,
        expandedLines,
        placedThreadIds,
        renderedLineNums: new Set<number>(),
        newNums: new Set(hunk.lines.map((l) => l.new_num)),
        q: {
          idx: annotationIndex,
          filePath: file.path,
          hunkIndex: hunkIdx,
          hunkLines: hunk.lines,
          mode,
          vis: commentVisibility,
        },
      };
      if (viewMode === "unified") {
        for (let lineIdx = 0; lineIdx < hunk.lines.length; lineIdx++) {
          pushUnifiedLine(b, hunk.lines[lineIdx], lineIdx);
        }
      } else {
        const sRows = splitRowsByHunk[hunkIdx];
        for (let splitRowIdx = 0; splitRowIdx < sRows.length; splitRowIdx++) {
          pushSplitRow(b, sRows[splitRowIdx], splitRowIdx);
        }
      }
      pushHunkFallbacks(b, hunk);
    }
  }

  pushUnplacedEscalations(rows, file.path, annotationIndex, viewMode, bodyCols);

  const cumulativeOffsets = new Array<number>(rows.length + 1);
  cumulativeOffsets[0] = 0;
  for (let i = 0; i < rows.length; i++) {
    cumulativeOffsets[i + 1] = cumulativeOffsets[i] + rows[i].height;
  }
  const totalHeight = cumulativeOffsets[rows.length];

  const block: FileBlock = {
    filePath: file.path,
    modelKey,
    rows,
    cumulativeOffsets,
    totalHeight,
    unifiedPairsByHunk,
    splitRowsByHunk,
    maxCols: preview ? { all: 0, left: 0, right: 0 } : computeMaxCols(file),
  };
  // Insertion-order eviction: oldest render variant goes first (typically a
  // stale annotation version or the other view mode).
  while (perFile.size >= BLOCK_CACHE_PER_PATH) {
    const oldest = perFile.keys().next().value;
    if (oldest === undefined) break;
    perFile.delete(oldest);
  }
  perFile.set(modelKey, block);
  return block;
}

export interface CrossFileModel {
  identity: string;
  rows: CrossFileFlatRow[];
  cumulativeOffsets: number[];
  totalHeight: number;
  fileStartRow: Map<string, number>;
  /** filePath → row index of each hunk's header row, indexed by hunkIdx */
  hunkStartRow: Map<string, number[]>;
  /** Tour pillar id → row index of its header. Empty outside the Tour. */
  pillarStartRow: Map<string, number>;
  rowFile: Uint32Array;
  threadRowIndex(threadId: string): number | null;
  findingRowIndex(findingId: string): number | null;
  unifiedPairsByFile: Map<string, UnifiedPair[][]>;
  splitRowsByFile: Map<string, SplitRow[][]>;
  /** Per-file widest-line columns — consumers aggregate over non-collapsed
   *  files to size the in-panel horizontal scroll range. */
  maxColsByFile: Map<string, MaxLineCols>;
}

export interface CrossFileInputs {
  files: FileView[];
  viewMode: "unified" | "split";
  mode: string;
  annotationIndex: AnnotationIndex;
  commentVisibility: CommentVisibility;
  snapshotKey: string;
  wrapCols?: number | null;
  previewPaths?: ReadonlySet<string>;
  sidePaths?: ReadonlySet<string>;
  sideWrapCols?: number | null;
  /** Tour only: one header row per pillar, placed above its anchor file. */
  pillarHeaders?: readonly PillarHeaderSpec[];
  expandedLines?: ExpandedLineMap;
}

const CROSS_FILE_LRU_LIMIT = 4;
const _crossFileLru = new Map<string, CrossFileModel>();

function emptyCrossFileModel(identity: string): CrossFileModel {
  return {
    identity,
    rows: [],
    cumulativeOffsets: [0],
    totalHeight: 0,
    fileStartRow: new Map(),
    hunkStartRow: new Map(),
    pillarStartRow: new Map(),
    rowFile: new Uint32Array(0),
    threadRowIndex: () => null,
    findingRowIndex: () => null,
    unifiedPairsByFile: new Map(),
    splitRowsByFile: new Map(),
    maxColsByFile: new Map(),
  };
}

export function getCrossFileModel(input: CrossFileInputs): CrossFileModel {
  const end = profileStart("diff_model");
  const identity = crossFileIdentity(input);
  const cached = _crossFileLru.get(identity);
  if (cached) {
    _crossFileLru.delete(identity);
    _crossFileLru.set(identity, cached);
  }
  const model = cached ?? buildCrossFileModel(input, identity);
  end?.({ hit: cached !== undefined, rows: model.rows.length, files: input.files.length });
  return model;
}

function crossFileIdentity(input: CrossFileInputs): string {
  const { files, viewMode, annotationIndex, commentVisibility, snapshotKey } = input;
  const wrapCols = input.wrapCols ?? null;
  let annFp = 17;
  for (const f of files) {
    annFp = (annFp * 31 + fileAnnotationFingerprint(f, annotationIndex)) | 0;
  }
  const previewFingerprint = JSON.stringify(
    files.filter((f) => input.previewPaths?.has(f.path)).map((f) => [f.path, f.preview_key ?? f.cache_key]),
  );
  const sideFingerprint = JSON.stringify(files.filter((f) => input.sidePaths?.has(f.path)).map((f) => f.path));
  const imageFingerprint = JSON.stringify(files.filter(isImagePreview).map((f) => [f.path, f.preview_key]));
  const pillarHeaders = input.pillarHeaders ?? [];
  const pillarFingerprint = pillarHeaders.length ? hashStr(JSON.stringify(pillarHeaders)) : 0;
  return `${snapshotKey}|${viewMode}|${annotationIndex.version}|${annFp}|${visBits(commentVisibility)}|w${wrapCols ?? 0}|${filesRenderFingerprint(files)}|p${previewFingerprint}|i${imageFingerprint}|s${sideFingerprint}|sw${input.sideWrapCols ?? 0}|t${pillarFingerprint}|e${expandedLinesKey(input.expandedLines ?? NO_EXPANDED_LINES)}`;
}

function buildCrossFileModel(input: CrossFileInputs, identity: string): CrossFileModel {
  const { files, viewMode, mode, annotationIndex, commentVisibility } = input;
  const wrapCols = input.wrapCols ?? null;
  const pillarHeaders = input.pillarHeaders ?? [];

  if (files.length === 0) {
    const model = emptyCrossFileModel(identity);
    insertLru(identity, model);
    return model;
  }

  pruneBlockCache(files);
  const blocks: FileBlock[] = new Array(files.length);
  let totalRowCount = 0;
  for (let i = 0; i < files.length; i++) {
    blocks[i] = getFileBlock({
      file: files[i],
      viewMode,
      mode,
      annotationIndex,
      commentVisibility,
      wrapCols,
      previewPaths: input.previewPaths,
      sidePaths: input.sidePaths,
      sideWrapCols: input.sideWrapCols,
      expandedLines: input.expandedLines,
    });
    totalRowCount += blocks[i].rows.length;
  }

  const { headersBefore, trailingHeaders } = placePillarHeaders(pillarHeaders, files);
  totalRowCount += pillarHeaders.length;

  const rows: CrossFileFlatRow[] = new Array(totalRowCount);
  const rowFile = new Uint32Array(totalRowCount);
  const cumulativeOffsets = new Array<number>(totalRowCount + 1);
  cumulativeOffsets[0] = 0;
  const fileStartRow = new Map<string, number>();
  const hunkStartRow = new Map<string, number[]>();
  const pillarStartRow = new Map<string, number>();
  const threadIdx = new Map<string, number>();
  const findingIdx = new Map<string, number>();
  const unifiedPairsByFile = new Map<string, UnifiedPair[][]>();
  const splitRowsByFile = new Map<string, SplitRow[][]>();
  const maxColsByFile = new Map<string, MaxLineCols>();

  let writeIdx = 0;
  const writeHeader = (spec: PillarHeaderSpec, fi: number) => {
    const row = pillarHeaderRow(spec);
    rows[writeIdx] = row;
    rowFile[writeIdx] = fi;
    cumulativeOffsets[writeIdx + 1] = cumulativeOffsets[writeIdx] + row.height;
    pillarStartRow.set(spec.pillarId, writeIdx);
    writeIdx++;
  };
  for (let fi = 0; fi < blocks.length; fi++) {
    const block = blocks[fi];
    for (const spec of headersBefore.get(block.filePath) ?? []) writeHeader(spec, fi);
    fileStartRow.set(block.filePath, writeIdx);
    const hunkStarts: number[] = [];
    hunkStartRow.set(block.filePath, hunkStarts);
    unifiedPairsByFile.set(block.filePath, block.unifiedPairsByHunk);
    splitRowsByFile.set(block.filePath, block.splitRowsByHunk);
    maxColsByFile.set(block.filePath, block.maxCols);
    for (const row of block.rows) {
      rows[writeIdx] = row;
      rowFile[writeIdx] = fi;
      cumulativeOffsets[writeIdx + 1] = cumulativeOffsets[writeIdx] + row.height;
      if (row.type === "hunk-header") {
        hunkStarts.push(writeIdx);
      } else if (row.type === "inline-thread" || row.type === "fallback-thread") {
        threadIdx.set(row.threadId, writeIdx);
      } else if (row.type === "inline-finding" || row.type === "fallback-finding") {
        findingIdx.set(row.findingId, writeIdx);
      }
      writeIdx++;
    }
  }
  for (const spec of trailingHeaders) writeHeader(spec, blocks.length - 1);
  const totalHeight = cumulativeOffsets[totalRowCount];

  const model: CrossFileModel = {
    identity,
    rows,
    cumulativeOffsets,
    totalHeight,
    fileStartRow,
    hunkStartRow,
    pillarStartRow,
    rowFile,
    threadRowIndex: (id) => {
      const v = threadIdx.get(id);
      return v === undefined ? null : v;
    },
    findingRowIndex: (id) => {
      const v = findingIdx.get(id);
      return v === undefined ? null : v;
    },
    unifiedPairsByFile,
    splitRowsByFile,
    maxColsByFile,
  };

  insertLru(identity, model);
  return model;
}

function placePillarHeaders(
  pillarHeaders: readonly PillarHeaderSpec[],
  files: readonly FileView[],
): { headersBefore: Map<string, PillarHeaderSpec[]>; trailingHeaders: PillarHeaderSpec[] } {
  const drawn = new Set(files.map((f) => f.path));
  const headersBefore = new Map<string, PillarHeaderSpec[]>();
  const trailingHeaders: PillarHeaderSpec[] = [];
  for (const spec of pillarHeaders) {
    const anchor = spec.anchorPath;
    if (anchor === null || !drawn.has(anchor)) {
      trailingHeaders.push(spec);
      continue;
    }
    const list = headersBefore.get(anchor);
    if (list) list.push(spec);
    else headersBefore.set(anchor, [spec]);
  }
  return { headersBefore, trailingHeaders };
}

function pillarHeaderRow(spec: PillarHeaderSpec): CrossFileFlatRow {
  return {
    type: "pillar-header",
    filePath: "",
    pillarId: spec.pillarId,
    index: spec.index,
    total: spec.total,
    title: spec.title,
    narrativeMarkdown: spec.narrativeMarkdown,
    height: estimatePillarHeaderHeight(spec.narrativeMarkdown),
    identity: `pillar-header:${spec.pillarId}`,
  };
}

function insertLru(identity: string, model: CrossFileModel): void {
  _crossFileLru.set(identity, model);
  while (_crossFileLru.size > CROSS_FILE_LRU_LIMIT) {
    const oldest = _crossFileLru.keys().next().value;
    if (oldest === undefined) break;
    _crossFileLru.delete(oldest);
  }
}

// ── applyCollapsedFiles memo ──────────────────────────────────────────────
// Cache up to 2 results (current collapse state + last expand/collapse op).
// Key: `${model.identity}::${sorted collapsed paths joined by \0}`.
// Returns the identical object reference on a hit → downstream $derived
// consumers see no change and skip re-render.
interface CollapsedCacheEntry {
  key: string;
  result: CrossFileModel;
}
const _collapsedCache: CollapsedCacheEntry[] = [];
const COLLAPSED_CACHE_SIZE = 2;

function collapsedCacheKey(modelIdentity: string, collapsedPaths: ReadonlySet<string>): string {
  if (collapsedPaths.size === 0) return `${modelIdentity}::`;
  return `${modelIdentity}::${[...collapsedPaths].sort().join("\x00")}`;
}

export function applyCollapsedFiles(
  model: CrossFileModel,
  collapsedPaths: ReadonlySet<string>,
): CrossFileModel {
  if (collapsedPaths.size === 0) return model;

  const memoKey = collapsedCacheKey(model.identity, collapsedPaths);
  for (const entry of _collapsedCache) {
    if (entry.key === memoKey) return entry.result;
  }

  const filteredRows: CrossFileFlatRow[] = [];
  const filteredRowFile: number[] = [];
  let skipBody = false;
  for (let i = 0; i < model.rows.length; i++) {
    const row = model.rows[i];
    if (row.type === "pillar-header") {
      // Opens the next pillar even when the file above it is collapsed.
      skipBody = false;
      filteredRows.push(row);
      filteredRowFile.push(model.rowFile[i]);
    } else if (row.type === "file-header") {
      skipBody = collapsedPaths.has(row.filePath);
      filteredRows.push(row);
      filteredRowFile.push(model.rowFile[i]);
    } else if (!skipBody) {
      filteredRows.push(row);
      filteredRowFile.push(model.rowFile[i]);
    }
  }

  if (filteredRows.length === model.rows.length) return model;

  const rowCount = filteredRows.length;
  const cumulativeOffsets = new Array<number>(rowCount + 1);
  cumulativeOffsets[0] = 0;
  const fileStartRow = new Map<string, number>();
  const hunkStartRow = new Map<string, number[]>();
  const pillarStartRow = new Map<string, number>();
  const threadIdx = new Map<string, number>();
  const findingIdx = new Map<string, number>();
  const rowFile = new Uint32Array(rowCount);

  // Every file's rows open with its file-header, so its hunk-headers land in
  // the array that header created.
  let hunkStarts: number[] = [];
  for (let i = 0; i < rowCount; i++) {
    const row = filteredRows[i];
    rowFile[i] = filteredRowFile[i];
    cumulativeOffsets[i + 1] = cumulativeOffsets[i] + row.height;
    if (row.type === "file-header") {
      fileStartRow.set(row.filePath, i);
      hunkStarts = [];
      hunkStartRow.set(row.filePath, hunkStarts);
    } else if (row.type === "pillar-header") {
      pillarStartRow.set(row.pillarId, i);
    } else if (row.type === "hunk-header") {
      hunkStarts.push(i);
    } else if (row.type === "inline-thread" || row.type === "fallback-thread") {
      threadIdx.set(row.threadId, i);
    } else if (row.type === "inline-finding" || row.type === "fallback-finding") {
      findingIdx.set(row.findingId, i);
    }
  }

  const result: CrossFileModel = {
    // Use the full sorted-paths signature so two different sets of the same
    // size (e.g. collapse A then swap to collapse B) don't share an identity.
    identity: memoKey,
    rows: filteredRows,
    cumulativeOffsets,
    totalHeight: cumulativeOffsets[rowCount],
    fileStartRow,
    hunkStartRow,
    pillarStartRow,
    rowFile,
    threadRowIndex: (id) => {
      const v = threadIdx.get(id);
      return v === undefined ? null : v;
    },
    findingRowIndex: (id) => {
      const v = findingIdx.get(id);
      return v === undefined ? null : v;
    },
    unifiedPairsByFile: model.unifiedPairsByFile,
    splitRowsByFile: model.splitRowsByFile,
    maxColsByFile: model.maxColsByFile,
  };

  _collapsedCache.push({ key: memoKey, result });
  if (_collapsedCache.length > COLLAPSED_CACHE_SIZE) _collapsedCache.shift();

  return result;
}

/** Pure annotation placement helpers for the diff view.
 *
 * Extracted from DiffView.svelte so the same placement logic can be reused
 * by the flat cross-file virtualizer.
 *
 * All exports are pure functions of their inputs. No Svelte state is captured.
 */

import {
  ALL_REVIEWERS,
  filterByAgent,
  type AgentFilter,
} from "$lib/aiReviewAgents";
import type {
  Ai,
  Confidence,
  FileView,
  FlatFinding,
  Line,
  ThreadView,
} from "$lib/pageTypes";
import type { FindingMark } from "$lib/protocol/generated/FindingMark";
import {
  ALL_VISIBLE,
  type CommentVisibility,
} from "./commentVisibility";

export { ALL_VISIBLE, type CommentVisibility };

export interface AnnotationIndex {
  /** `${file}:${line}` → findings anchored to that line. */
  findingsByFileLine: Map<string, FlatFinding[]>;
  /** `${file}` → findings without a line anchor. */
  findingsByFile: Map<string, FlatFinding[]>;
  /** finding id → finding. Fast lookup for flat model row dispatch. */
  findingMap: Map<string, FlatFinding>;
  findingFiles: Set<string>;
  /** thread id → thread snapshot. Includes both ai.threads and per-hunk threads. */
  threadMap: Map<string, ThreadView>;
  /** Thread IDs owned by a finding (rendered inside the finding card, not as standalone thread). */
  findingThreadIds: Set<string>;
  /** `${path}#${hunkIdx}` → ThreadView[] from `file.hunks[].threads`. */
  threadsByHunk: Map<string, ThreadView[]>;
  /** Per-file thread anchor ranges for persistent multi-line highlights. */
  threadRangesByFile: Map<string, ThreadAnchorRange[]>;
  /** Stable hash; see annotationVersion. */
  version: number;
}

export interface ThreadAnchorRange {
  threadId: string;
  start: number;
  end: number;
  side: "old" | "new";
}

export function threadAnchorEnd(t: ThreadView): number {
  if (t.line_end != null && t.line_end > t.line) return t.line_end;
  return t.line;
}

export function threadReviewSide(t: ThreadView): "old" | "new" {
  return t.side === "LEFT" ? "old" : "new";
}

/** Split-view pane for a finding. New-side if the line has a new_num; old-side
 *  only when it is a del-only line. No line → new (matches unset thread side). */
export function findingReviewSide(f: FlatFinding, hunkLines: Line[]): "old" | "new" {
  if (f.line === null) return "new";
  if (hunkLines.some((l) => l.new_num === f.line)) return "new";
  if (hunkLines.some((l) => l.kind === "del" && l.old_num === f.line)) return "old";
  return "new";
}

export function lineInThreadAnchorRange(
  t: ThreadView,
  line: number,
  side: "old" | "new" | null,
): boolean {
  if (side !== null && side !== threadReviewSide(t)) return false;
  const end = threadAnchorEnd(t);
  const start = Math.min(t.line, end);
  const hi = Math.max(t.line, end);
  return line >= start && line <= hi;
}

type AiInput = Pick<Ai, "threads" | "findings">;

export type AiWithResolved = AiInput & { resolved_findings?: FlatFinding[] };

export type FindingView = {
  showResolved: boolean;
  minTrust: Confidence;
};

/**
 * Mirrors the engine's `Confidence::trust_rank`: lower is more trustworthy.
 *
 * Exported for the card that orders rows by grade — one ranking, so the sort
 * and the gate cannot disagree about which grade outranks which.
 */
export const TRUST_RANK: Record<Confidence, number> = {
  confirmed: 0,
  tentative: 1,
  informational: 2,
  dropped: 3,
};

const FINDING_MARK_LABEL: Record<FindingMark, string> = {
  important: "Important",
  nit: "Nit",
  "pre-existing": "Pre-existing",
};

export function findingMarkLabel(finding: Pick<FlatFinding, "mark">): string | null {
  return finding.mark === null ? null : FINDING_MARK_LABEL[finding.mark];
}

export function findingPlaceTags(finding: Pick<FlatFinding, "place" | "earlier_review">): string[] {
  const tags: string[] = [];
  if (finding.earlier_review) tags.push("from an earlier review");
  if (finding.place === "unverified") tags.push("may have moved");
  if (finding.place === "outside_hunks") tags.push("outside diff");
  return tags;
}

export function findingDrawable(finding: Pick<FlatFinding, "place">): boolean {
  return finding.place !== "detached";
}

const CONFIDENCE_GLYPH: Record<Confidence, string> = {
  confirmed: "✓",
  tentative: "?",
  informational: "i",
  dropped: "✗",
};

/** The one-letter glyph a grade draws as. Both front ends and every surface in
 *  this one use it, so a grade reads the same wherever it appears. */
export function confidenceGlyph(confidence: Confidence): string {
  return CONFIDENCE_GLYPH[confidence];
}

/**
 * Escalations need human review even when their confidence is below the gate.
 *
 * Activity is not this function's business: the backend never sends a dropped
 * finding, and resolved ones arrive in their own array.
 */
export function findingPassesTrust(f: FlatFinding, minTrust: Confidence): boolean {
  return f.arbiter_verdict === "escalated" || TRUST_RANK[f.confidence] <= TRUST_RANK[minTrust];
}

/**
 * The findings the diff should draw.
 *
 * Resolved findings travel in a separate array so nothing reading `findings`
 * changes meaning; this is the one place they merge back in, and only when the
 * viewer has asked. The gate then applies to both.
 */
export function findingsForDiff(ai: AiWithResolved, view: FindingView): FlatFinding[] {
  const visible = view.showResolved
    ? [...ai.findings, ...(ai.resolved_findings ?? [])]
    : ai.findings;
  return visible.filter((f) => findingPassesTrust(f, view.minTrust));
}

export type FindingSeverityFilter = "all" | FlatFinding["severity"];

/** The reviewer-side filters an index is built under; both default to showing everything. */
export interface AnnotationFilters {
  agentFilter?: AgentFilter;
  severityFilter?: FindingSeverityFilter;
}

/** One hunk's lookup inputs. The row builders create it once per hunk, so the
 *  per-row queries below take only what varies by row. */
export interface HunkQuery {
  idx: AnnotationIndex;
  filePath: string;
  hunkIndex: number;
  hunkLines: Line[];
  mode: string;
  vis?: CommentVisibility;
}

function lineNum(line: Line): number | null {
  return line.new_num ?? line.old_num;
}

function hashStr(s: string): number {
  let h = 5381;
  for (let i = 0; i < s.length; i++) {
    h = ((h * 33) ^ s.charCodeAt(i)) | 0;
  }
  return h;
}

function findingVersion(f: FlatFinding): number {
  return hashStr(f.id) + (f.thread_id ? hashStr(f.thread_id) : 0) +
    (f.arbiter_verdict ? hashStr(f.arbiter_verdict) : 0) +
    hashStr(`${f.file}:${f.line}:${f.hunk_index}:${f.place}:${f.earlier_review}`);
}

export function annotationVersion(
  ai: AiInput,
  files: FileView[],
  mode: string,
  vis: CommentVisibility,
  { agentFilter = ALL_REVIEWERS, severityFilter = "all" }: AnnotationFilters = {},
): number {
  let h = 17;
  for (const t of ai.threads) {
    h = (h * 31 + hashStr(t.id) + (t.resolved ? 1 : 0) + (t.stale ? 2 : 0) + (t.unverified ? 4 : 0)) | 0;
  }
  for (const f of ai.findings) h = (h * 31 + findingVersion(f)) | 0;
  h = (h * 31 + files.length) | 0;
  for (const file of files) {
    for (const hunk of file.hunks) {
      h = (h * 31 + hunk.threads.length) | 0;
      for (const t of hunk.threads) h = (h * 31 + hashStr(t.id) + (t.resolved ? 1 : 0)) | 0;
    }
  }
  h =
    (h * 31 +
      (vis.hideAll ? 1 : 0) +
      (vis.hideResolved ? 2 : 0) +
      (vis.hideOutdated ? 4 : 0) +
      (vis.hideComments ? 8 : 0) +
      (vis.hideFindings ? 16 : 0) +
      (vis.hideQuestions ? 32 : 0) +
      (vis.hideNotes ? 64 : 0)) |
    0;
  h = (h * 31 + hashStr(mode)) | 0;
  h = (h * 31 + hashStr(agentFilter)) | 0;
  h = (h * 31 + hashStr(severityFilter)) | 0;
  return h;
}

function visibleFindingsFor(
  findings: FlatFinding[],
  visibility: CommentVisibility,
  { agentFilter = ALL_REVIEWERS, severityFilter = "all" }: AnnotationFilters,
): FlatFinding[] {
  if (visibility.hideFindings) return [];
  return filterByAgent(findings, agentFilter).filter(
    (f) => findingDrawable(f) && (severityFilter === "all" || f.severity === severityFilter),
  );
}

export function buildAnnotationIndex(
  ai: AiInput,
  files: FileView[],
  mode: string,
  visibility: CommentVisibility,
  filters: AnnotationFilters = {},
): AnnotationIndex {
  const visibleFindings = visibleFindingsFor(ai.findings, visibility, filters);
  const findingsByFileLine = new Map<string, FlatFinding[]>();
  const findingsByFile = new Map<string, FlatFinding[]>();
  for (const f of visibleFindings) {
    if (f.line === null) {
      const bucket = findingsByFile.get(f.file);
      if (bucket) bucket.push(f);
      else findingsByFile.set(f.file, [f]);
    } else {
      const k = `${f.file}:${f.line}`;
      const bucket = findingsByFileLine.get(k);
      if (bucket) bucket.push(f);
      else findingsByFileLine.set(k, [f]);
    }
  }

  const threadMap = new Map<string, ThreadView>();
  for (const t of ai.threads) threadMap.set(t.id, t);

  const threadsByHunk = new Map<string, ThreadView[]>();
  for (const file of files) {
    for (let i = 0; i < file.hunks.length; i++) {
      const hunk = file.hunks[i];
      threadsByHunk.set(`${file.path}#${i}`, hunk.threads);
      for (const t of hunk.threads) {
        if (!threadMap.has(t.id)) threadMap.set(t.id, t);
      }
    }
  }

  const findingMap = new Map<string, FlatFinding>();
  const findingThreadIds = new Set<string>();
  const findingFiles = new Set<string>();
  for (const f of visibleFindings) {
    findingMap.set(f.id, f);
    findingFiles.add(f.file);
  }
  for (const f of ai.findings) {
    if (f.thread_id) findingThreadIds.add(f.thread_id);
  }

  const threadRangesByFile = new Map<string, ThreadAnchorRange[]>();
  for (const t of threadMap.values()) {
    const end = threadAnchorEnd(t);
    if (end === 0 && t.line === 0) continue;
    const bucket = threadRangesByFile.get(t.file) ?? [];
    bucket.push({
      threadId: t.id,
      start: Math.min(t.line, end),
      end: Math.max(t.line, end),
      side: threadReviewSide(t),
    });
    threadRangesByFile.set(t.file, bucket);
  }

  return {
    findingsByFileLine,
    findingsByFile,
    findingMap,
    findingFiles,
    threadMap,
    findingThreadIds,
    threadsByHunk,
    threadRangesByFile,
    version: annotationVersion(ai, files, mode, visibility, filters),
  };
}

/** Branch mode: match hunk_index when set. Other modes: line number only. */
function findingMatchesHunk(f: FlatFinding, hunkIndex: number, mode: string): boolean {
  if (mode !== "branch") return true;
  return f.hunk_index === null || f.hunk_index === hunkIndex;
}

export function findingBelongsToHunk(
  f: FlatFinding,
  filePath: string,
  hunkIndex: number,
  hunk: { new_start: number; new_count: number },
  mode: string,
): boolean {
  if (f.file !== filePath) return false;
  if (f.hunk_index !== null) return f.hunk_index === hunkIndex;
  if (f.line !== null) {
    return f.line >= hunk.new_start && f.line < hunk.new_start + hunk.new_count;
  }
  return mode === "branch" ? false : f.hunk_index === hunkIndex;
}

export function findingsForLine(
  q: HunkQuery,
  targetLine: number,
  skipDelDuplicate: boolean,
): FlatFinding[] {
  const { idx, filePath, hunkIndex, hunkLines, mode } = q;
  const candidates = idx.findingsByFileLine.get(`${filePath}:${targetLine}`) ?? [];
  return candidates.filter((f) => {
    if (!findingMatchesHunk(f, hunkIndex, mode)) return false;
    if (skipDelDuplicate && hunkLines.some((l) => l.new_num === targetLine)) return false;
    return true;
  });
}

export function findingRendersInline(
  f: FlatFinding,
  filePath: string,
  hunkIndex: number,
  hunkLines: Line[],
  mode: string,
): boolean {
  if (f.file !== filePath || f.line === null) return false;
  if (!findingMatchesHunk(f, hunkIndex, mode)) return false;
  for (const line of hunkLines) {
    const ln = lineNum(line);
    if (ln !== f.line) continue;
    if (line.kind === "del" && hunkLines.some((l) => l.new_num === f.line)) continue;
    return true;
  }
  return false;
}

export function hunkLevelFindings(
  idx: AnnotationIndex,
  filePath: string,
  hunkIndex: number,
  hunk: { new_start: number; new_count: number },
  mode: string,
): FlatFinding[] {
  const candidates = idx.findingsByFile.get(filePath) ?? [];
  return candidates.filter((f) => findingBelongsToHunk(f, filePath, hunkIndex, hunk, mode));
}

export function fallbackFindings(
  q: HunkQuery,
  hunk: { new_start: number; new_count: number },
): FlatFinding[] {
  const { idx, filePath, hunkIndex, hunkLines, mode } = q;
  const lo = hunk.new_start;
  const hi = hunk.new_start + hunk.new_count;
  const out: FlatFinding[] = [];
  for (let ln = lo; ln < hi; ln++) {
    const candidates = idx.findingsByFileLine.get(`${filePath}:${ln}`) ?? [];
    for (const f of candidates) {
      if (findingBelongsToHunk(f, filePath, hunkIndex, hunk, mode) &&
          !findingRendersInline(f, filePath, hunkIndex, hunkLines, mode)) {
        out.push(f);
      }
    }
  }
  return out;
}

export function findingsForSplitRow(
  q: HunkQuery,
  leftLn: number | null,
  rightLn: number | null,
): FlatFinding[] {
  const out: FlatFinding[] = [];
  const seen = new Set<string>();
  for (const ln of [rightLn, leftLn]) {
    if (ln === null) continue;
    for (const f of findingsForLine(q, ln, false)) {
      if (seen.has(f.id)) continue;
      seen.add(f.id);
      out.push(f);
    }
  }
  return out;
}

function visibleThreads(
  threads: ThreadView[],
  findingThreadIds: Set<string>,
  vis: CommentVisibility,
): ThreadView[] {
  if (vis.hideAll) return [];
  return threads.filter(
    (t) =>
      !findingThreadIds.has(t.id) &&
      !(vis.hideComments && t.kind === "comment") &&
      !(vis.hideQuestions && t.kind === "question") &&
      !(vis.hideNotes && t.kind === "note") &&
      !(vis.hideResolved && t.resolved) &&
      !(vis.hideOutdated && t.stale),
  );
}

export function threadsForLine(
  q: HunkQuery,
  line: number,
  side: "old" | "new" | null = null,
): ThreadView[] {
  const { idx, filePath, hunkIndex, vis = ALL_VISIBLE } = q;
  const threads = idx.threadsByHunk.get(`${filePath}#${hunkIndex}`) ?? [];
  return visibleThreads(threads, idx.findingThreadIds, vis).filter((t) => {
    if (side !== null && threadReviewSide(t) !== side) return false;
    return threadAnchorEnd(t) === line;
  });
}

export function lineHasAnchorRangeHighlight(
  idx: AnnotationIndex,
  filePath: string,
  line: number,
  side: "old" | "new" | null,
  vis: CommentVisibility = ALL_VISIBLE,
): boolean {
  const ranges = idx.threadRangesByFile.get(filePath);
  if (!ranges) return false;
  for (const r of ranges) {
    if (side !== null && side !== r.side) continue;
    if (line < r.start || line > r.end) continue;
    const t = idx.threadMap.get(r.threadId);
    if (!t) continue;
    if (visibleThreads([t], idx.findingThreadIds, vis).length === 0) continue;
    return true;
  }
  return false;
}

export function fallbackThreadsForHunk(
  q: HunkQuery,
  renderedLineNums: Set<number>,
): ThreadView[] {
  const { idx, filePath, hunkIndex, vis = ALL_VISIBLE } = q;
  const threads = idx.threadsByHunk.get(`${filePath}#${hunkIndex}`) ?? [];
  return visibleThreads(threads, idx.findingThreadIds, vis).filter((t) => {
    const end = threadAnchorEnd(t);
    return !renderedLineNums.has(end) && !renderedLineNums.has(t.line);
  });
}

/** Exposed for callers that need the visibility filter against a raw thread list
 *  (e.g. DiffView's current template that filters `hunk.threads` directly). */
export function applyThreadVisibility(
  threads: ThreadView[],
  findingThreadIds: Set<string>,
  vis: CommentVisibility,
): ThreadView[] {
  return visibleThreads(threads, findingThreadIds, vis);
}

import type { DiffStale, TriagePriorityFileView, TriageView } from "$lib/pageTypes";
import type { PillTone } from "$lib/pillTone";
import { longAge } from "$lib/relativeTime";

/**
 * What the triage card shows before anything is opened, and what its one
 * button does: the pills, the one-line teasers of its collapsed rows, and the
 * verdict-to-command mapping. Everything here is a pure read of the snapshot,
 * so the card's first impression is testable without mounting it.
 */

const VERDICT_LABELS: Record<string, string> = {
  general: "General review",
  expert: "Expert review",
  arena: "Arena debate",
  professor: "Professor",
  skip: "Skip deep review",
};

export function verdictLabel(primary: string): string {
  return VERDICT_LABELS[primary] ?? primary;
}

export type TriageGuard = NonNullable<TriageView["guard"]>;

/** The guard, only when the agent cited where it is checked (ADR 0039). */
export function evidencedGuard(triage: TriageView): TriageGuard | null {
  const guard = triage.guard;
  return guard && guard.evidence ? guard : null;
}

export interface TriagePill {
  label: string;
  tone: PillTone;
  /** Hover text; the pill itself stays one or two words. */
  title?: string;
}

const RISK_TONE: Record<string, PillTone> = {
  high: "risk-high",
  medium: "risk-med",
  med: "risk-med",
  low: "risk-low",
};

const RISK_WORD: Record<string, string> = { med: "medium" };

function plural(n: number, word: string): string {
  return `${n} ${word} finding${n === 1 ? "" : "s"}`;
}

/**
 * The next step once a review has graded the diff, which says more than the
 * routing call triage made before anything was read. `null` until then.
 */
export function reviewedNext(triage: TriageView): string | null {
  const u = triage.review_update;
  if (!u) return null;
  if (u.next === "fix") return `Fix ${plural(u.high, "high")}`;
  if (u.next === "check") return `Check ${plural(u.med, "medium")}`;
  return "Nothing flagged — read the diff";
}

/** Who graded it, for the line under the verdict. */
export function reviewedBy(triage: TriageView): string {
  const by = triage.review_update?.reviewed_by ?? [];
  return by.length > 0 ? `Updated by review · ${by.join(", ")}` : "Updated by review";
}

/** Priority files as the review regraded them, falling back to triage's. */
export function priorityFiles(triage: TriageView): TriagePriorityFileView[] {
  return triage.review_update?.priority_files ?? triage.priority_files;
}

/** `isolated` is the good case and `broad` the one to slow down for; `contained` is the norm. */
const REACH_TONE: Record<string, PillTone> = {
  broad: "warning",
  contained: "neutral",
  isolated: "success",
};

const PEOPLE_LABEL: Record<string, string> = {
  none: "no person",
  one: "1 person",
  two: "2 people",
};

const PEOPLE_TONE: Record<string, PillTone> = {
  none: "success",
  one: "neutral",
  two: "warning",
};

function peoplePill(triage: TriageView): TriagePill | null {
  const people = triage.people_needed;
  if (!people) return null;
  return {
    label: PEOPLE_LABEL[people.level] ?? "people unknown",
    tone: PEOPLE_TONE[people.level] ?? "neutral",
    title: ["People needed", ...people.reasons].join("\n"),
  };
}

/**
 * The pills in reading order: how many people it needs, how risky, how far it
 * reaches, whether a guard keeps it off, how sure the agent is, and how big
 * the diff is. A signal the triage did not record gets no pill.
 */
export function summaryPills(triage: TriageView): TriagePill[] {
  const pills: TriagePill[] = [];

  const people = peoplePill(triage);
  if (people) pills.push(people);

  const reviewed = triage.review_update;
  if (reviewed) {
    const word = RISK_WORD[reviewed.approx_risk] ?? reviewed.approx_risk;
    pills.push({
      label: `${word} risk`,
      tone: RISK_TONE[reviewed.approx_risk] ?? "neutral",
      title: triage.approx_risk
        ? `From the review's findings; triage estimated ${triage.approx_risk}`
        : "From the review's findings",
    });
  } else if (triage.approx_risk) {
    pills.push({
      label: `${triage.approx_risk} risk`,
      tone: RISK_TONE[triage.approx_risk] ?? "neutral",
      title: "Approximate risk of the whole diff",
    });
  }

  const reach = triage.reach ?? "unknown";
  if (reach !== "unknown") {
    pills.push({
      label: `${reach} reach`,
      tone: REACH_TONE[reach] ?? "neutral",
      title: "How much existing code the change touches",
    });
  }

  const guard = evidencedGuard(triage);
  if (guard) {
    const what = guard.name ? `${guard.kind} ${guard.name}` : guard.kind;
    pills.push({
      label: "guarded",
      tone: "success",
      title: `${what} · ${guard.evidence}`,
    });
  }

  const sensitiveReasons = (triage.sensitive ?? []).filter((reason) => reason.evidence.trim().length > 0);
  if (sensitiveReasons.length > 0) {
    pills.push({
      label: "sensitive",
      tone: "warning",
      title: sensitiveReasons.map((reason) => `${reason.kind} · ${reason.evidence}`).join("\n"),
    });
  }

  if (triage.confidence) {
    pills.push({
      label: `${triage.confidence} confidence`,
      tone: "neutral",
      title: "How sure the triage is of its verdict",
    });
  }

  const files = triage.files_changed;
  if (files > 0) {
    pills.push({ label: `${files} ${files === 1 ? "file" : "files"}`, tone: "neutral" });
  }

  return pills;
}

/**
 * What the follow-up button does for a verdict. `arena` opens the launcher;
 * `skip` and an unknown verdict do nothing.
 */
export type FollowUp =
  | { kind: "command"; command: string; args: Record<string, unknown> }
  | { kind: "arena" };

export function followUpFor(triage: TriageView, scope: string): FollowUp | null {
  switch (triage.verdict_primary) {
    case "general":
      return { kind: "command", command: "run_ai_review", args: { scope } };
    case "expert": {
      // An expert verdict with no named expert still needs a reviewer; security
      // is the lens the triage prompt weights most.
      const kinds =
        triage.experts.length > 0
          ? triage.experts.map((id) => `expert:${id}`)
          : ["expert:security"];
      return {
        kind: "command",
        command: "run_ai_scoped_review",
        args: { scope, paths: [], reviewerKinds: kinds },
      };
    }
    case "professor":
      return {
        kind: "command",
        command: "run_ai_professor_review",
        args: { scope, focusPrompt: null },
      };
    case "arena":
      return { kind: "arena" };
    default:
      return null;
  }
}

/** Whether the reach row has anything to show beyond its pill. */
export function hasReachDetail(triage: TriageView): boolean {
  if ((triage.reach ?? "unknown") === "unknown") return false;
  return (
    Boolean(triage.reach_reason) ||
    (triage.touch_points ?? []).length > 0 ||
    evidencedGuard(triage) !== null
  );
}

/** The reach row's teaser: the reason, or the first touch point when the agent gave none. */
export function reachPreview(triage: TriageView): string {
  return previewLine(triage.reach_reason ?? "") || (triage.touch_points ?? [])[0] || "";
}

const HORIZONTAL_RULE = /^\s*([-*_])(\s*\1){2,}\s*$/;
const CODE_FENCE = /^\s*(`{3,}|~{3,})/;
const BLOCK_PREFIX = /^\s*(#{1,6}\s+|[-*+]\s+|\d+\.\s+|>\s*)+/;

/**
 * The first line of a markdown text with its markup stripped, for a collapsed
 * row's teaser. Rules and fences are skipped, since they carry no words.
 * Underscores stay: `snake_case` identifiers are common in these texts and
 * emphasis with underscores is not.
 */
export function previewLine(text: string): string {
  for (const raw of text.split("\n")) {
    if (HORIZONTAL_RULE.test(raw) || CODE_FENCE.test(raw)) continue;
    const line = stripInline(raw);
    if (line) return line;
  }
  return "";
}

/** A private-use character marks a held code span; it never occurs in agent text. */
const HOLD = String.fromCharCode(0xe000);

function stripInline(raw: string): string {
  // Code spans keep their text verbatim: `src/**/*.ts` must not lose its stars.
  const code: string[] = [];
  const held = raw.replace(/`([^`]*)`/g, (_, span: string) => `${HOLD}${code.push(span) - 1}${HOLD}`);
  const stripped = held
    .replace(BLOCK_PREFIX, "")
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/[`*]/g, "");
  // Every held span is HOLD index HOLD, so the odd parts of a split are indices.
  return stripped
    .split(HOLD)
    .map((part, i) => (i % 2 === 1 ? (code[Number(part)] ?? "") : part))
    .join("")
    .trim();
}

export function basename(path: string): string {
  const i = path.lastIndexOf("/");
  return i === -1 ? path : path.slice(i + 1);
}

/** The top priority file and why, as the Priority files row's teaser. */
export function filesPreview(files: TriagePriorityFileView[]): string {
  const top = files[0];
  if (!top) return "";
  return top.reason ? `${basename(top.path)} · ${top.reason}` : top.path;
}

const PRIORITY_DOT: Record<string, string> = {
  high: "bg-risk-high",
  medium: "bg-risk-med",
  med: "bg-risk-med",
  low: "bg-risk-low",
};

/** The dot before a priority file; `info` and anything unexpected read as muted. */
export function priorityDotClass(risk: string): string {
  return PRIORITY_DOT[risk] ?? "bg-muted";
}

/** One labelled line under the impression. Prose and a code-styled part stay
 *  apart so the card can set the code in mono without parsing text. */
export interface Takeaway {
  key: "reach" | "touch" | "guard" | "sensitive";
  label: string;
  text: string;
  code?: string;
  /** True when the triage recorded nothing: shown dim rather than dropped, so
   *  "nothing sensitive" reads as a finding, not as an omission. */
  empty?: boolean;
}

const MAX_TOUCH_POINTS = 3;

/**
 * The impression's supporting lines, read only from fields the triage already
 * carries. Reach, Touches and Guard appear when the agent said something;
 * Sensitive always appears, since its absence is the point (ADR 0039: only
 * evidenced reasons count).
 */
export function takeaways(triage: TriageView): Takeaway[] {
  const rows: Takeaway[] = [];

  const reach = triage.reach ?? "unknown";
  if (reach !== "unknown" && triage.reach_reason) {
    rows.push({ key: "reach", label: "Reach", text: triage.reach_reason });
  }

  const touch = (triage.touch_points ?? []).slice(0, MAX_TOUCH_POINTS);
  if (touch.length > 0) {
    rows.push({ key: "touch", label: "Touches", text: "", code: touch.join("  ") });
  }

  const guard = evidencedGuard(triage);
  if (guard) {
    rows.push({
      key: "guard",
      label: "Guard",
      text: guard.name ? `${guard.kind} ${guard.name}` : guard.kind,
      code: guard.evidence,
    });
  }

  const sensitive = (triage.sensitive ?? []).filter((r) => r.evidence.trim().length > 0);
  if (sensitive.length > 0) {
    rows.push({
      key: "sensitive",
      label: "Sensitive",
      text: sensitive.map((r) => r.kind).join(", "),
      code: sensitive[0].evidence,
    });
  } else {
    rows.push({ key: "sensitive", label: "Sensitive", text: "Nothing evidenced", empty: true });
  }
  return rows;
}

const OID_DISPLAY_LEN = 7;

export interface TriageFreshness {
  stale: boolean;
  /** "fresh · 2 min ago" or "stale · built from 7be0d14". */
  text: string;
}

/**
 * Whether the triage still describes what origin has, and what to call it.
 *
 * Two signals: `triage.fresh` says whether the triage matches the on-screen
 * diff, and `diffStale` says whether origin has moved past the commit that diff
 * was built from. A fresh triage on a stale diff was built from that commit, so
 * the chip names it. A triage that no longer matches the on-screen diff was not
 * built from `built_from_oid`, and its own `diff_hash` is a diff hash, not a
 * commit, so the chip labels it as a diff rather than "built from".
 */
export function triageFreshness(
  triage: TriageView,
  diffStale: Pick<DiffStale, "built_from_oid"> | null | undefined,
  now: number = Date.now(),
): TriageFreshness {
  if (!triage.fresh) {
    const hash = (triage.diff_hash ?? "").slice(0, OID_DISPLAY_LEN);
    return { stale: true, text: hash ? `stale · diff ${hash}` : "stale" };
  }
  if (diffStale) {
    const built = diffStale.built_from_oid.slice(0, OID_DISPLAY_LEN);
    return { stale: true, text: built ? `stale · built from ${built}` : "stale" };
  }
  const age = triage.created_at ? longAge(triage.created_at, now) : "";
  return { stale: false, text: age ? `fresh · ${age}` : "fresh" };
}

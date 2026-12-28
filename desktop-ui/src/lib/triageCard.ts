import type { DiffStale, TriagePriorityFileView, TriageView } from "$lib/pageTypes";
import type { PillTone } from "$lib/pillTone";
import { longAge } from "$lib/relativeTime";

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

export function evidencedGuard(triage: TriageView): TriageGuard | null {
  const guard = triage.guard;
  return guard && guard.evidence ? guard : null;
}

export interface TriagePill {
  label: string;
  tone: PillTone;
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

export function reviewedNext(triage: TriageView): string | null {
  const u = triage.review_update;
  if (!u) return null;
  if (u.next === "fix") return `Fix ${plural(u.high, "high")}`;
  if (u.next === "check") return `Check ${plural(u.med, "medium")}`;
  return "Nothing flagged — read the diff";
}

export function reviewedBy(triage: TriageView): string {
  const by = triage.review_update?.reviewed_by ?? [];
  return by.length > 0 ? `Updated by review · ${by.join(", ")}` : "Updated by review";
}

export function priorityFiles(triage: TriageView): TriagePriorityFileView[] {
  return triage.review_update?.priority_files ?? triage.priority_files;
}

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

export type FollowUp =
  | { kind: "command"; command: string; args: Record<string, unknown> }
  | { kind: "arena" };

export function followUpFor(triage: TriageView, scope: string): FollowUp | null {
  switch (triage.verdict_primary) {
    case "general":
      return { kind: "command", command: "run_ai_review", args: { scope } };
    case "expert": {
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

export function hasReachDetail(triage: TriageView): boolean {
  if ((triage.reach ?? "unknown") === "unknown") return false;
  return (
    Boolean(triage.reach_reason) ||
    (triage.touch_points ?? []).length > 0 ||
    evidencedGuard(triage) !== null
  );
}

export function reachPreview(triage: TriageView): string {
  return previewLine(triage.reach_reason ?? "") || (triage.touch_points ?? [])[0] || "";
}

const HORIZONTAL_RULE = /^\s*([-*_])(\s*\1){2,}\s*$/;
const CODE_FENCE = /^\s*(`{3,}|~{3,})/;
const BLOCK_PREFIX = /^\s*(#{1,6}\s+|[-*+]\s+|\d+\.\s+|>\s*)+/;

export function previewLine(text: string): string {
  for (const raw of text.split("\n")) {
    if (HORIZONTAL_RULE.test(raw) || CODE_FENCE.test(raw)) continue;
    const line = stripInline(raw);
    if (line) return line;
  }
  return "";
}

const HOLD = String.fromCharCode(0xe000);

function stripInline(raw: string): string {
  const code: string[] = [];
  const held = raw.replace(/`([^`]*)`/g, (_, span: string) => `${HOLD}${code.push(span) - 1}${HOLD}`);
  const stripped = held
    .replace(BLOCK_PREFIX, "")
    .replace(/!\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/\[([^\]]+)\]\([^)]*\)/g, "$1")
    .replace(/[`*]/g, "");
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

export function priorityDotClass(risk: string): string {
  return PRIORITY_DOT[risk] ?? "bg-muted";
}

export interface Takeaway {
  key: "reach" | "touch" | "guard" | "sensitive";
  label: string;
  text: string;
  code?: string;
  empty?: boolean;
}

const MAX_TOUCH_POINTS = 3;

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
  text: string;
}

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

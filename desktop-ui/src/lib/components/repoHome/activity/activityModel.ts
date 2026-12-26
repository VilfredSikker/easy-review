import type { Activity } from "$lib/protocol/generated/Activity";
import type { ActivityArea } from "$lib/protocol/generated/ActivityArea";
import type { ActivityResult } from "$lib/protocol/generated/ActivityResult";
import type { ActivityRow } from "$lib/protocol/generated/ActivityRow";
import type { ActivityTrigger } from "$lib/protocol/generated/ActivityTrigger";
import type { ActivityTriggerKind } from "$lib/protocol/generated/ActivityTriggerKind";

export type TriggerFilter = "all" | "reviews" | "you" | "setup" | "automatic";
export type AreaFilter = "everything" | ActivityArea;

const TRIGGER_KINDS: Record<Exclude<TriggerFilter, "all">, ActivityTriggerKind[]> = {
  reviews: ["review_run"],
  you: ["user"],
  setup: ["setup_run"],
  automatic: ["watcher", "map_extract", "mcp"],
};

export const TRIGGER_FILTERS: { value: TriggerFilter; label: string }[] = [
  { value: "all", label: "All" },
  { value: "reviews", label: "Reviews" },
  { value: "you", label: "You" },
  { value: "setup", label: "Setup" },
  { value: "automatic", label: "Automatic" },
];

export const AREA_FILTERS: { value: AreaFilter; label: string }[] = [
  { value: "everything", label: "Everything" },
  { value: "knowledge", label: "Knowledge" },
  { value: "memory", label: "Memory" },
  { value: "map", label: "Architecture" },
  { value: "setup", label: "Setup" },
];

export function triggerFilter(value: string | null | undefined): TriggerFilter {
  return TRIGGER_FILTERS.find((option) => option.value === value)?.value ?? "all";
}

export function areaFilter(value: string | null | undefined): AreaFilter {
  return AREA_FILTERS.find((option) => option.value === value)?.value ?? "everything";
}

export function filterRows(rows: ActivityRow[], trigger: TriggerFilter, area: AreaFilter): ActivityRow[] {
  return rows.filter(
    (row) =>
      (trigger === "all" || TRIGGER_KINDS[trigger].includes(row.trigger.kind)) &&
      (area === "everything" || row.area === area),
  );
}

export function triggerCounts(activity: Activity): Record<TriggerFilter, number> {
  const of = (kinds: ActivityTriggerKind[]) =>
    activity.byTrigger.filter((count) => kinds.includes(count.trigger)).reduce((sum, count) => sum + count.entries, 0);
  return {
    all: activity.byTrigger.reduce((sum, count) => sum + count.entries, 0),
    reviews: of(TRIGGER_KINDS.reviews),
    you: of(TRIGGER_KINDS.you),
    setup: of(TRIGGER_KINDS.setup),
    automatic: of(TRIGGER_KINDS.automatic),
  };
}

export function areaCounts(activity: Activity): Record<AreaFilter, number> {
  const of = (area: ActivityArea) => activity.byArea.find((count) => count.area === area)?.entries ?? 0;
  return {
    everything: activity.byArea.reduce((sum, count) => sum + count.entries, 0),
    knowledge: of("knowledge"),
    memory: of("memory"),
    map: of("map"),
    setup: of("setup"),
  };
}

export interface DayGroup {
  key: string;
  label: string;
  rows: ActivityRow[];
}

function dayKey(date: Date): string {
  return `${date.getFullYear()}-${date.getMonth() + 1}-${date.getDate()}`;
}

function dayLabel(date: Date, now: Date): string {
  if (dayKey(date) === dayKey(now)) return "Today";
  const yesterday = new Date(now.getFullYear(), now.getMonth(), now.getDate() - 1);
  if (dayKey(date) === dayKey(yesterday)) return "Yesterday";
  return date.toLocaleDateString("en-GB", {
    weekday: "short",
    day: "numeric",
    month: "short",
    ...(date.getFullYear() === now.getFullYear() ? {} : { year: "numeric" }),
  });
}

export function groupByDay(rows: ActivityRow[], now: Date): DayGroup[] {
  const groups: DayGroup[] = [];
  for (const row of rows) {
    const date = new Date(row.at);
    const key = dayKey(date);
    const last = groups.at(-1);
    if (last?.key === key) last.rows.push(row);
    else groups.push({ key, label: dayLabel(date, now), rows: [row] });
  }
  return groups;
}

export function timeOfDay(at: string): string {
  return new Date(at).toLocaleTimeString("en-GB", { hour: "2-digit", minute: "2-digit" });
}

export const AREA_LABELS: Record<ActivityArea, string> = {
  knowledge: "Knowledge",
  memory: "Memory",
  map: "Architecture",
  setup: "Setup",
};

const SUBJECT_LABELS: Record<string, string> = {
  repo_profile: "Repo profile",
  risk_rules: "Risk rules",
  memory: "Memory",
  knowledge: "Knowledge docs",
  arch_map: "Architecture map",
  setup_dismissal: "Cleared your “Not now”",
};

export function subjectLabel(subject: string): string {
  return SUBJECT_LABELS[subject] ?? subject;
}

const CHANGES: Record<string, string> = {
  memory_added: "Added a memory entry",
  memory_edited: "Edited a memory entry",
  memory_deleted: "Deleted a memory entry",
  memory_enabled: "Turned a memory entry on",
  memory_disabled: "Turned a memory entry off",
  memory_changed: "Changed memory entries",
  knowledge_doc_added: "Added a knowledge doc",
  knowledge_doc_edited: "Edited a knowledge doc",
  knowledge_doc_deleted: "Deleted a knowledge doc",
  knowledge_doc_checked: "Checked a knowledge doc against the code",
  knowledge_proposed: "Proposed a knowledge change",
  knowledge_pending_kept: "Kept a proposed knowledge change",
  knowledge_pending_rejected: "Rejected a proposed knowledge change",
  knowledge_routes_followed: "Moved doc routes to follow the map",
  knowledge_part_followed: "Made a doc follow a map part",
  knowledge_threshold_set: "Set the out-of-date threshold",
  knowledge_refresh_offered: "Offered to refresh a knowledge doc",
  setup_offered: "Suggested running setup again",
  risk_rules_written: "Rewrote the risk rules",
  proposals_invalid: "A review's proposals could not be read",
  map_extracted: "Re-extracted the map",
  map_imported: "Imported a map",
  map_extract_failed: "The map was not extracted",
  head_moved: "The default branch moved",
  setup_written: "Setup ran",
  setup_undone: "Undid a setup run",
};

export interface ChangeText {
  title: string;
  detail: string;
}

export function changeText(row: ActivityRow): ChangeText {
  const { kind, subjects } = row.change;
  const title = CHANGES[kind] ?? kind.replaceAll("_", " ");
  if (kind === "setup_written" || kind === "setup_undone") {
    return { title, detail: subjects.map(subjectLabel).join(", ") };
  }
  const named = subjects.filter((subject) => !subject.startsWith("warnings:") && subject !== "knowledge_settings");
  const warnings = Number(subjects.find((subject) => subject.startsWith("warnings:"))?.slice("warnings:".length) ?? 0);
  if (warnings > 0) return { title, detail: `${warnings} ${warnings === 1 ? "warning" : "warnings"}` };
  const shown = named.slice(0, 3).map(subjectLabel).join(", ");
  return { title, detail: named.length > 3 ? `${shown} +${named.length - 3}` : shown };
}

export function triggerText(trigger: ActivityTrigger): string {
  switch (trigger.kind) {
    case "review_run": {
      const flow = trigger.flow.replaceAll("_", " ");
      const name = flow.includes("review") ? flow : `${flow} review`;
      const titled = name.charAt(0).toUpperCase() + name.slice(1);
      return trigger.pr === null ? titled : `${titled} · PR #${trigger.pr}`;
    }
    case "user":
      return `You · ${trigger.action.replaceAll("_", " ")}`;
    case "setup_run":
      return "Setup run";
    case "watcher":
      return `Watcher · ${trigger.reason.replaceAll("_", " ")}`;
    case "map_extract":
      return `Map extract · ${trigger.commit.slice(0, 7)}`;
    case "mcp":
      return `MCP · ${trigger.tool}`;
  }
}

export const RESULTS: Record<ActivityResult, { label: string; tone: string }> = {
  applied: { label: "Applied", tone: "text-success" },
  waiting: { label: "Waiting for you", tone: "text-accent" },
  kept: { label: "Kept", tone: "text-success" },
  kept_after_edit: { label: "Kept after edit", tone: "text-success" },
  rejected: { label: "Rejected", tone: "text-fg-3" },
  marked_out_of_date: { label: "Marked out of date", tone: "text-warning" },
  undone: { label: "Undone", tone: "text-warning" },
  invalid: { label: "Invalid", tone: "text-error" },
};

export function runOf(row: ActivityRow): string | null {
  return row.area === "setup" && row.trigger.kind === "setup_run" ? row.trigger.run : null;
}

const PARTIAL = ["memory", "knowledge"];
const UNDOABLE = ["memory", "repo_profile", "risk_rules", "knowledge"];

export interface RunArea {
  subject: string;
  label: string;
  state: "written" | "restored" | "restored_unchanged" | "not_restored" | "kept";
}

export interface SkippedArea {
  label: string;
  reason: string;
}

function areaState(subject: string, undo: ActivityRow | undefined, canRetry: boolean): RunArea["state"] {
  if (!undo) return "written";
  if (undo.change.subjects.includes(subject)) return PARTIAL.includes(subject) ? "restored_unchanged" : "restored";
  return canRetry && UNDOABLE.includes(subject) ? "not_restored" : "kept";
}

export interface SetupRunView {
  runId: string;
  written: ActivityRow;
  areas: RunArea[];
  undone: boolean;
  canUndo: boolean;
  restores: string[];
  skipped: SkippedArea[];
  alsoFromRun: ActivityRow[];
}

function touchedSubject(row: ActivityRow): string[] {
  if (row.result === "waiting" || row.result === "rejected" || row.result === "invalid") return [];
  if (row.change.kind === "setup_written") return row.change.subjects;
  if (row.change.kind === "risk_rules_written") return ["risk_rules"];
  if (row.area === "memory") return ["memory"];
  if (row.area === "knowledge" && row.change.kind !== "knowledge_threshold_set") return ["knowledge"];
  return [];
}

function skippedAreas(subjects: string[], later: ActivityRow[]): SkippedArea[] {
  const touched = new Set(later.flatMap(touchedSubject));
  return subjects.flatMap((subject) => {
    const label = subjectLabel(subject);
    if (subject === "arch_map") return [{ label, reason: "undo never changes the map" }];
    if (!UNDOABLE.includes(subject) || !touched.has(subject)) return [];
    const reason = PARTIAL.includes(subject) ? "the ones changed since this run are kept" : "changed since this run";
    return [{ label, reason }];
  });
}

export function setupRunView(rows: ActivityRow[], runId: string): SetupRunView | null {
  const sameRun = (row: ActivityRow) => row.trigger.kind === "setup_run" && row.trigger.run === runId;
  const at = rows.findIndex((row) => runOf(row) === runId && row.change.kind === "setup_written");
  const written = rows[at];
  if (!written) return null;
  const undo = rows.find((row) => runOf(row) === runId && row.change.kind === "setup_undone");
  const later = rows.slice(0, at).filter((row) => !sameRun(row));
  const subjects = written.change.subjects;
  const skipped = skippedAreas(subjects, later);
  return {
    runId,
    written,
    areas: subjects.map((subject) => ({
      subject,
      label: subjectLabel(subject),
      state: areaState(subject, undo, written.canUndo),
    })),
    undone: !!undo && !written.canUndo,
    canUndo: written.canUndo,
    restores: subjects
      .filter((subject) => UNDOABLE.includes(subject))
      .filter((subject) => PARTIAL.includes(subject) || !skipped.some((area) => area.label === subjectLabel(subject)))
      .map(subjectLabel),
    skipped,
    alsoFromRun: rows.filter((row) => sameRun(row) && row.area !== "setup"),
  };
}

export function latestRun(rows: ActivityRow[]): string | null {
  const row = rows.find((candidate) => candidate.change.kind === "setup_written" && runOf(candidate) !== null);
  return row ? runOf(row) : null;
}

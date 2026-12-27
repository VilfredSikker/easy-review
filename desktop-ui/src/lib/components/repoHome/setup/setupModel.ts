import type { RepoSetupInstruction } from "$lib/protocol/generated/RepoSetupInstruction";
import type { RepoSetupInstructionStatus } from "$lib/protocol/generated/RepoSetupInstructionStatus";
import type { RepoSetupSummary } from "$lib/protocol/generated/RepoSetupSummary";
import type { SetupRunStep } from "$lib/protocol/generated/SetupRunStep";
import type { SetupRunSummary } from "$lib/protocol/generated/SetupRunSummary";
import type { SetupStepResult } from "$lib/protocol/generated/SetupStepResult";

export const READ_AGAIN = "read_again";

const STEPS: Record<string, string> = {
  read_repo: "Scan the repo",
  extract_map: "Extract the architecture map",
  digest_instructions: "Read instruction files",
  rank_risk_rules: "Write risk rules",
  read_github_feedback: "GitHub feedback",
  condense_github_replies: "Condense GitHub replies",
  write_results: "Save the results",
  clear_not_now: "Clear “Not now”",
};

const SUBJECTS: Record<string, string> = {
  arch_map: "architecture map",
  dismissal: "“Not now”",
  knowledge: "knowledge docs",
  memory: "memory",
  profile: "repo profile",
  risk_rules: "risk rules",
};

export const RESULTS: Record<SetupStepResult, { label: string; tone: string }> = {
  done: { label: "Done", tone: "text-add-fg" },
  unchanged: { label: "Unchanged", tone: "text-fg-3" },
  skipped: { label: "Skipped", tone: "text-warning" },
  failed: { label: "Failed", tone: "text-error" },
};

export function stepLabel(step: string): string {
  return STEPS[step] ?? step;
}

export function stepSource(step: Pick<SetupRunStep, "agent">): string {
  return step.agent ? `Agent ${step.agent}, read-only` : "No agent";
}

export function wroteLine(step: Pick<SetupRunStep, "wrote">): string {
  return step.wrote.length > 0 ? step.wrote.map((subject) => SUBJECTS[subject] ?? subject).join(", ") : "Nothing";
}

export function duration(ms: number): string {
  if (ms < 1000) return "<1 s";
  const seconds = Math.round(ms / 1000);
  if (seconds < 60) return `${seconds} s`;
  return `${Math.floor(seconds / 60)} m ${seconds % 60} s`;
}

export function runLine(run: SetupRunSummary, format: (at: Date) => string = shortWhen): string {
  const at = new Date(run.at);
  const total = run.steps.reduce((sum, step) => sum + step.tookMs, 0);
  return [
    Number.isNaN(at.getTime()) ? run.at : format(at),
    duration(total),
    run.result === "undone" ? "undone" : null,
  ]
    .filter(Boolean)
    .join(" · ");
}

function shortWhen(at: Date): string {
  return at.toLocaleString(undefined, { dateStyle: "medium", timeStyle: "short" });
}

export interface InstructionRow {
  path: string;
  label: string;
  tone: string;
}

const ADR_DIR = "docs/adr/";

function statusRow(path: string, status: RepoSetupInstructionStatus, read: boolean): InstructionRow {
  if (!read) return { path, label: "Not read yet", tone: "text-fg-3" };
  if (status === "current") return { path, label: "Same", tone: "text-add-fg" };
  const label = { added: "New since setup", changed: "Changed since setup", removed: "Removed since setup" }[status];
  return { path, label, tone: "text-warning" };
}

function adrRow(records: RepoSetupInstruction[], read: boolean): InstructionRow {
  const present = records.filter((file) => file.status !== "removed").length;
  const path = `${ADR_DIR} (${present})`;
  const moved = (["added", "changed", "removed"] as const)
    .map((status) => ({ status, count: records.filter((file) => file.status === status).length }))
    .filter(({ count }) => count > 0);
  if (!read || moved.length === 0) return statusRow(path, "current", read);
  const words = { added: "new", changed: "changed", removed: "removed" };
  return { path, label: moved.map(({ status, count }) => `${count} ${words[status]}`).join(", "), tone: "text-warning" };
}

export function instructionRows(files: RepoSetupInstruction[], read: boolean): InstructionRow[] {
  const records = files.filter((file) => file.path.startsWith(ADR_DIR));
  const rows = files.filter((file) => !file.path.startsWith(ADR_DIR)).map((file) => statusRow(file.path, file.status, read));
  return records.length > 0 ? [...rows, adrRow(records, read)] : rows;
}

export function profileRows(summary: RepoSetupSummary): { label: string; value: string }[] {
  return [
    { label: "Languages", value: summary.languages.join(", ") },
    { label: "Frameworks", value: summary.frameworks.join(", ") },
    { label: "Build", value: summary.buildCommands.join(", ") },
    { label: "Test", value: summary.testCommands.join(", ") },
  ].filter((row) => row.value.length > 0);
}

export function thresholdFrom(text: string): number | null {
  const match = /^\s*(\d{1,3})\s*%?\s*$/.exec(text);
  const pct = match ? Number(match[1]) : NaN;
  return pct >= 1 && pct <= 100 ? pct : null;
}

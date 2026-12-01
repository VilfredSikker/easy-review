import { reviewRunVisible } from "./reviewRunCard";
import { activeJobCount, type RunningJob } from "./runningJobs";
import type { AgentCommandStatus, BackgroundTaskSnapshot, ReviewFlowSnapshot } from "./types";

export type PillTone = "running" | "need" | "done" | "failed";

export interface RunningPillView {
  tone: PillTone;
  text: string;
  extra: number;
}

const FLOW_STATE_LABEL: Partial<Record<ReviewFlowSnapshot["state"], string>> = {
  triaging: "triaging",
  finding: "finding",
  verifying: "verifying",
};

export function ownAgentCommands(
  commands: readonly AgentCommandStatus[] | null | undefined,
  tasks: readonly BackgroundTaskSnapshot[] | null | undefined,
): AgentCommandStatus[] {
  const mirrored = new Set((tasks ?? []).map((t) => `${t.kind}\u0000${t.status}`));
  return (commands ?? []).filter((c) => !mirrored.has(`${c.name}\u0000${c.status}`));
}

export function otherJobs(
  jobs: readonly RunningJob[],
  flow: ReviewFlowSnapshot | null | undefined,
): RunningJob[] {
  if (!flow) return [...jobs];
  const owned = new Set<string>();
  for (const t of flow.tasks ?? []) {
    if (t.background_task_id) owned.add(`task:${t.background_task_id}`);
  }
  if (flow.arena_run_id) owned.add(`arena:${flow.arena_run_id}`);
  return jobs.filter((j) => !owned.has(j.id));
}

export function runningPillView(
  flow: ReviewFlowSnapshot | null | undefined,
  jobs: readonly RunningJob[],
): RunningPillView | null {
  const others = otherJobs(jobs, flow);
  const active = activeJobCount(others);
  if (reviewRunVisible(flow)) {
    if (flow.state === "awaiting_confirmation") {
      return { tone: "need", text: "Review needs confirmation", extra: active };
    }
    if (flow.state === "done") {
      return { tone: "need", text: `Review · ${flow.awaiting_accept} to accept`, extra: active };
    }
    return { tone: "running", text: `Review · ${FLOW_STATE_LABEL[flow.state] ?? "stopping"}`, extra: active };
  }
  if (active > 0) return { tone: "running", text: `${active} running`, extra: 0 };
  if (others.length === 0) return null;
  if (others.some((j) => j.status === "failed")) return { tone: "failed", text: "AI failed", extra: 0 };
  return { tone: "done", text: "AI done", extra: 0 };
}

export interface ReviewRing {
  arc: number;
  circumference: number;
  label: string;
  complete: boolean;
}

export function reviewRing(reviewed: number, total: number, radius = 6): ReviewRing {
  const circumference = 2 * Math.PI * radius;
  const done = Math.max(0, Math.min(reviewed, total));
  return {
    arc: total > 0 ? (circumference * done) / total : 0,
    circumference,
    label: `${done}/${total} reviewed`,
    complete: total > 0 && done === total,
  };
}

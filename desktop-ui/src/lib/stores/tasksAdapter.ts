import type { Command } from "$lib/protocol/generated/Command";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { TaskJob } from "$lib/protocol/generated/TaskJob";
import type { ResourceClient } from "$lib/protocol/client";
import type { AgentCommandStatus, AgentLogEntry, PageView, BackgroundTask } from "$lib/pageTypes";
import { profileLogRateLimited, profileRequested } from "$lib/profileLog";
import { elapsedMs } from "$lib/profileTimer";
import { viewTaskTarget } from "$lib/viewIdentity";
import { JOBS } from "./annotationsAdapter";
import type { ResourceStore } from "./resourceStore";

type Args = Record<string, unknown>;

export type Every = (fn: () => void, ms: number) => () => void;

const every: Every = (fn, ms) => {
  const handle = setInterval(fn, ms);
  return () => clearInterval(handle);
};

function text(value: unknown): string {
  return typeof value === "string" ? value : "";
}

function nullable(value: unknown): string | null {
  return typeof value === "string" ? value : null;
}

function list(value: unknown): string[] {
  return Array.isArray(value) ? value.filter((v): v is string => typeof v === "string") : [];
}

function scoped(tab: TabKey, a: Args, paths: string[], reviewers: string[]): Command {
  return {
    kind: "run_scoped_review",
    tab,
    scope: text(a.scope),
    paths,
    reviewers,
    focusPrompt: nullable(a.focusPrompt ?? a.focus_prompt),
  };
}

export function runCommand(command: string, a: Args, tab: TabKey | null): Command | null {
  if (command === "run_pr_triage") {
    return { kind: "run_pr_triage", projectId: text(a.projectId), prNumber: Number(a.prNumber) };
  }
  if (command === "run_branch_triage") {
    return { kind: "run_branch_triage", projectId: text(a.projectId), branch: text(a.branch) };
  }
  if (tab === null) return null;
  switch (command) {
    case "run_ai_review":
      return { kind: "run_review", tab, scope: text(a.scope) };
    case "generate_tour":
      return { kind: "generate_tour", tab };
    case "run_importance_agent":
      return { kind: "run_importance_agent", tab };
    case "generate_diagram":
      return { kind: "generate_diagram", tab, diagramKind: text(a.kind), customPrompt: nullable(a.customPrompt) };
    case "run_ai_expert_review":
      return { kind: "run_expert_review", tab, scope: text(a.scope), expertId: text(a.expertId) };
    case "run_ai_professor_review":
      return scoped(tab, a, [], ["professor"]);
    case "run_ai_triage_review":
      return scoped(tab, a, [], ["triage"]);
    case "run_ai_review_files":
      return scoped(tab, a, list(a.paths), ["general"]);
    case "run_ai_validate":
      return { kind: "run_validate", tab, scope: text(a.scope) };
    case "send_note_to_agent":
      return { kind: "send_note_to_agent", tab, noteId: text(a.noteId) };
    case "fix_findings":
      return { kind: "fix_findings", tab, findingIds: Array.isArray(a.findingIds) ? list(a.findingIds) : null };
    case "run_ai_scoped_review":
      return scoped(tab, a, list(a.paths), list(a.reviewerKinds));
    default:
      return null;
  }
}

export function taskCommand(command: string, a: Args): Command | null {
  switch (command) {
    case "cancel_queued_review":
      return { kind: "cancel_queued_task", id: text(a.id) };
    case "cancel_running_review":
      return { kind: "cancel_running_task", id: text(a.id) };
    default:
      return null;
  }
}

/**
 * Whether `task` targets the tab `view` paints: the same repo, PR, remote
 * and branch label, in any bucket.
 */
function onPaintedTab(task: TaskJob, view: PageView): boolean {
  const target = viewTaskTarget(view);
  return (
    target !== null &&
    task.repo_root === target.repo_root &&
    task.pr_number === target.pr_number &&
    task.remote_repo === target.remote_repo &&
    task.branch_label === target.branch_label
  );
}

function asSnapshot(task: TaskJob): BackgroundTask {
  return { ...task, recent_log: [] };
}

interface TasksAdapterDeps {
  store: Pick<ResourceStore, "get" | "send" | "whenAt">;
  client: Pick<ResourceClient, "fetch">;
  activeKey: () => TabKey | null;
  logs: Map<string, AgentLogEntry[]>;
}

const LOG_LINES = 200;

function sameLog(a: readonly AgentLogEntry[], b: readonly AgentLogEntry[]): boolean {
  if (a.length !== b.length) return false;
  for (let i = a.length - 1; i >= 0; i -= 1) {
    const x = a[i];
    const y = b[i];
    if (x.text !== y.text || x.source !== y.source || x.command_name !== y.command_name) return false;
  }
  return true;
}

export class TasksAdapter {
  private readonly readAt = new Map<string, string>();

  constructor(private readonly deps: TasksAdapterDeps) {}

  private rows(): TaskJob[] | null {
    const held = this.deps.store.get(JOBS)?.value;
    return held?.kind === "jobs" ? held.tasks : null;
  }

  private snapshots: { rows: TaskJob[]; tasks: BackgroundTask[] } | null = null;

  tasks(): BackgroundTask[] | null {
    const rows = this.rows();
    if (rows === null) return null;
    if (this.snapshots?.rows !== rows) this.snapshots = { rows, tasks: rows.map(asSnapshot) };
    return this.snapshots.tasks;
  }

  overlay(raw: PageView): PageView {
    const rows = this.rows();
    if (rows === null) return raw;
    const painted = rows.filter((task) => onPaintedTab(task, raw));
    const commands: AgentCommandStatus[] = [];
    for (const task of painted) {
      if (!commands.some((c) => c.name === task.kind)) {
        commands.push({ name: task.kind, status: task.status, error: task.error ?? null });
      }
    }
    const log = painted.flatMap((task) => this.deps.logs.get(task.id) ?? []);
    return {
      ...raw,
      background_tasks: this.tasks() ?? [],
      agent_commands: commands,
      agent_log: log.slice(-LOG_LINES),
    };
  }

  async refreshLogs(view: PageView | null): Promise<void> {
    const rows = this.rows();
    if (rows === null) return;
    const listed = new Set(rows.map((task) => task.id));
    for (const id of [...this.deps.logs.keys()]) if (!listed.has(id)) this.deps.logs.delete(id);
    for (const id of [...this.readAt.keys()]) if (!listed.has(id)) this.readAt.delete(id);
    if (!view) return;
    const painted = rows.filter((task) => onPaintedTab(task, view));
    const started = profileRequested() ? performance.now() : null;
    let changed = 0;
    const due = painted.filter((task) => task.status === "running" || this.readAt.get(task.id) !== task.status);
    await Promise.all(
      due.map(async (task) => {
        const lines = await this.log(task.id);
        const held = this.deps.logs.get(task.id);
        if (!held || !sameLog(held, lines)) {
          this.deps.logs.set(task.id, lines);
          changed += 1;
        }
        this.readAt.set(task.id, task.status);
      }),
    );
    if (started !== null && due.length > 0) {
      profileLogRateLimited(
        "task_logs_refresh",
        { ms: elapsedMs(started), read: due.length, changed },
        2,
      );
    }
  }

  route(command: string, args: Args = {}): Promise<void> | null {
    const tab = this.deps.activeKey();
    const run = runCommand(command, args, tab);
    // The host's started or queued notice is the run's one message.
    if (run !== null) return this.send(run);
    // Any key answers whether the command is a run on a tab.
    if (tab === null && runCommand(command, args, 0) !== null) {
      return Promise.reject(new Error(`${command}: no tab is open`));
    }
    const wire = taskCommand(command, args);
    return wire === null ? null : this.send(wire);
  }

  async log(id: string): Promise<AgentLogEntry[]> {
    const [entry] = await this.deps.client.fetch([{ kind: "task_log", id }]);
    const value: Resource | undefined = entry?.value;
    return value?.kind === "task_log" ? value.lines : [];
  }

  /**
   * Keeps a task panel's log current: once on open, since a `jobs` row
   * carries no tail, then every second while the task runs. Returns the
   * stop.
   */
  follow(id: string, live: boolean, show: (lines: AgentLogEntry[]) => void, tick: Every = every): () => void {
    let cancelled = false;
    const read = async () => {
      try {
        const lines = await this.log(id);
        if (!cancelled && (live || lines.length > 0)) show(lines);
      } catch {
        // A pruned task stops answering; the snapshot tail stays on screen.
      }
    };
    void read();
    const stop = live ? tick(() => void read(), 1000) : () => {};
    return () => {
      cancelled = true;
      stop();
    };
  }

  private async send(command: Command): Promise<void> {
    let ack;
    try {
      ack = await this.deps.store.send(command);
    } catch (e) {
      throw new Error((e as { message?: string }).message ?? String(e), { cause: e });
    }
    await Promise.all(ack.changed.map(({ key, version }) => this.deps.store.whenAt(key, version)));
  }
}

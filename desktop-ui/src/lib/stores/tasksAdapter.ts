import type { Command } from "$lib/protocol/generated/Command";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { TaskJob } from "$lib/protocol/generated/TaskJob";
import type { ResourceClient } from "$lib/protocol/client";
import type { AgentCommandStatus, AgentLogEntry, PageView, BackgroundTask } from "$lib/pageTypes";
import { profileStart } from "$lib/perf/span";
import { viewTaskTarget } from "$lib/viewIdentity";
import { JOBS } from "./annotationsAdapter";
import type { ResourceStore } from "./resourceStore";

type Args = Record<string, unknown>;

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
      return { kind: "run_validate", tab, scope: text(a.scope), acceptedOnly: a.acceptedOnly === true };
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

interface Follower {
  live: boolean;
  show: (lines: AgentLogEntry[]) => void;
}

export class TasksAdapter {
  private readonly readAt = new Map<string, string>();
  private readonly followers = new Map<string, Set<Follower>>();

  constructor(private readonly deps: TasksAdapterDeps) {}

  private rows(): TaskJob[] | null {
    const held = this.deps.store.get(JOBS)?.value;
    return held?.kind === "jobs" ? held.tasks : null;
  }

  tasks(): BackgroundTask[] | null {
    return this.rows();
  }

  overlay(raw: PageView): PageView {
    const rows = this.rows();
    if (rows === null) return raw;
    const painted = rows.filter((task) => onPaintedTab(task, raw));
    const commands: AgentCommandStatus[] = [];
    for (const task of painted) {
      if (!commands.some((c) => c.name === task.kind)) {
        commands.push({
          name: task.kind,
          status: task.status,
          error: task.error ?? null,
          started_at_ms: task.started_at_ms,
          finished_at_ms: task.finished_at_ms,
        });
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
    const followed = [...this.followers].filter(([, set]) => [...set].some((f) => f.live)).map(([id]) => id);
    const due = new Set(followed);
    if (rows !== null) {
      const listed = new Set(rows.map((task) => task.id));
      for (const id of [...this.deps.logs.keys()]) if (!listed.has(id) && !this.followers.has(id)) this.deps.logs.delete(id);
      for (const id of [...this.readAt.keys()]) if (!listed.has(id)) this.readAt.delete(id);
    }
    const painted = view && rows ? rows.filter((task) => onPaintedTab(task, view)) : [];
    for (const task of painted) {
      if (task.status === "running" || this.readAt.get(task.id) !== task.status) due.add(task.id);
    }
    const fetched = await Promise.all(
      [...due].map(async (id) => ({ id, lines: await this.log(id).catch(() => null) })),
    );
    const end = profileStart("task_logs_refresh");
    let changed = 0;
    for (const { id, lines } of fetched) {
      if (lines === null) continue;
      if (this.keep(id, lines)) changed += 1;
      const task = painted.find((row) => row.id === id);
      if (task) this.readAt.set(id, task.status);
    }
    if (due.size > 0) end?.({ read: due.size, changed });
  }

  private keep(id: string, lines: AgentLogEntry[]): boolean {
    const held = this.deps.logs.get(id);
    const changed = !held || !sameLog(held, lines);
    if (changed) this.deps.logs.set(id, lines);
    const kept = changed ? lines : held;
    for (const follower of this.followers.get(id) ?? []) follower.show(kept);
    return changed;
  }

  route(command: string, args: Args = {}): Promise<void> | null {
    const tab = this.deps.activeKey();
    const run = runCommand(command, args, tab);
    if (run !== null) return this.send(run);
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

  follow(id: string, live: boolean, show: (lines: AgentLogEntry[]) => void): () => void {
    const follower: Follower = { live, show };
    const set = this.followers.get(id) ?? new Set<Follower>();
    this.followers.set(id, set.add(follower));
    const held = this.deps.logs.get(id);
    if (held) show(held);
    void this.log(id)
      .then((lines) => {
        if (set.has(follower) && (live || lines.length > 0)) this.keep(id, lines);
      })
      .catch(() => {});
    return () => {
      set.delete(follower);
      if (set.size === 0 && this.followers.get(id) === set) this.followers.delete(id);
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

import { describe, expect, it } from "bun:test";
import type { Ack } from "$lib/protocol/generated/Ack";
import type { Command } from "$lib/protocol/generated/Command";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { PageView } from "$lib/pageTypes";
import { JOBS } from "./annotationsAdapter";
import { runCommand, TasksAdapter } from "./tasksAdapter";

const TAB = 4;
const TASK = {
  id: "review:1",
  kind: "review",
  label: "Review",
  target_label: "feature",
  scope: "branch",
  repo_root: "/repo",
  branch_label: "feature",
  pr_number: null,
  remote_repo: null,
  er_dir: "/bucket",
  status: "running",
  error: null,
  started_at_ms: 1,
  finished_at_ms: null,
  cost_usd_est: null,
};
const HELD: Resource = { kind: "jobs", ai_replies: [], arena_runs: [], review_flows: [], tasks: [TASK], triage: [], pr_list_refresh: false };

function adapter(
  logs = new Map<string, { command_name: string; source: string; text: string }[]>(),
  held: Resource = HELD,
  activeKey: number | null = TAB,
  fetchedLines = [{ command_name: "review", source: "stdout", text: "host" }],
) {
  const sent: Command[] = [];
  const toasts: string[] = [];
  const fetched: ResourceKey[] = [];
  const awaited: string[] = [];
  const shown = { toast: (message: string) => toasts.push(message) };
  const tasks = new TasksAdapter({
    ...shown,
    activeKey: () => activeKey,
    logs,
    store: {
      get: (key: ResourceKey) => (key.kind === JOBS.kind ? { key, version: 2, value: held } : undefined) as never,
      send: async (command: Command) => {
        sent.push(command);
        return { changed: [{ key: JOBS, version: 3 }], created: null } satisfies Ack;
      },
      whenAt: async (key: ResourceKey, version: number) => {
        awaited.push(`${key.kind}@${version}`);
      },
    },
    client: {
      fetch: async (keys: ResourceKey[]) => {
        fetched.push(...keys);
        const value: Resource = { kind: "task_log", lines: fetchedLines };
        return keys.map((key) => ({ key, version: 0, value }));
      },
    },
  });
  return { tasks, sent, fetched, awaited, logs, toasts };
}

describe("TasksAdapter", () => {
  it("lists the tasks jobs holds and nothing the view carried", () => {
    const raw = { background_tasks: [{ ...TASK, id: "triage:9" }] } as unknown as PageView;
    expect(adapter().tasks.overlay(raw).background_tasks?.map((t) => t.id)).toEqual(["review:1"]);
  });

  it("stops any task through er_send, listed in jobs or not", async () => {
    const { tasks, sent, awaited } = adapter();
    await tasks.route("cancel_running_review", { id: "review:1" });
    await tasks.route("cancel_queued_review", { id: "triage:9" });
    expect(sent).toEqual([
      { kind: "cancel_running_task", id: "review:1" },
      { kind: "cancel_queued_task", id: "triage:9" },
    ]);
    expect(awaited).toEqual(["jobs@3", "jobs@3"]);
  });

  it("reads any task's log through task_log", async () => {
    const { tasks, fetched } = adapter();
    expect((await tasks.log("triage:9")).map((l) => l.text)).toEqual(["host"]);
    expect(fetched).toEqual([{ kind: "task_log", id: "triage:9" }]);
  });

  it("refuses a run on a tab while no tab is open, and still sends a sidebar triage", async () => {
    const { tasks, sent } = adapter(undefined, HELD, null);
    await expect(tasks.route("run_ai_review", { scope: "branch" }) ?? Promise.resolve()).rejects.toThrow(
      "no tab is open",
    );
    await tasks.route("run_pr_triage", { projectId: "p", prNumber: 7 });
    expect(sent).toEqual([{ kind: "run_pr_triage", projectId: "p", prNumber: 7 }]);
    expect(tasks.route("refresh_diff", {})).toBeNull();
  });

  it("sends a run through er_send keyed to the active tab and waits for jobs", async () => {
    const { tasks, sent, awaited } = adapter();
    await tasks.route("run_ai_review", { scope: "branch" });
    await tasks.route("run_ai_triage_review", { scope: "current" });
    expect(sent).toEqual([
      { kind: "run_review", tab: TAB, scope: "branch" },
      { kind: "run_scoped_review", tab: TAB, scope: "current", paths: [], reviewers: ["triage"], focusPrompt: null },
    ]);
    expect(awaited).toEqual(["jobs@3", "jobs@3"]);
  });

  it("maps every run command the page sends", () => {
    const names = [
      "run_ai_review",
      "generate_tour",
      "run_importance_agent",
      "generate_diagram",
      "run_ai_expert_review",
      "run_ai_professor_review",
      "run_ai_triage_review",
      "run_ai_review_files",
      "run_ai_scoped_review",
      "run_ai_validate",
      "fix_findings",
    ];
    for (const name of names) expect(runCommand(name, {}, TAB)).not.toBeNull();
    expect(runCommand("refresh_diff", {}, TAB)).toBeNull();
  });

  it("asks for only the accepted findings when the page says so", () => {
    expect(runCommand("run_ai_validate", { scope: "branch", acceptedOnly: true }, TAB)).toMatchObject({ acceptedOnly: true });
    expect(runCommand("run_ai_validate", { scope: "branch" }, TAB)).toMatchObject({ acceptedOnly: false });
  });

  it("sends a sidebar triage through er_send with no tab", async () => {
    const { tasks, sent } = adapter();
    await tasks.route("run_pr_triage", { projectId: "p", prNumber: 7 });
    await tasks.route("run_branch_triage", { projectId: "p", branch: "feature" });
    expect(sent).toEqual([
      { kind: "run_pr_triage", projectId: "p", prNumber: 7 },
      { kind: "run_branch_triage", projectId: "p", branch: "feature" },
    ]);
    expect(runCommand("run_pr_triage", { projectId: "p", prNumber: 7 }, null)).not.toBeNull();
    expect(runCommand("run_ai_review", {}, null)).toBeNull();
  });

  it("shows the painted tab's host tasks in the agent output by target, in any bucket", async () => {
    const tour = { ...TASK, id: "tour:2", kind: "tour", er_dir: "/tour-bucket" };
    const held: Resource = { ...HELD, tasks: [TASK, tour] } as Resource;
    const { tasks, logs } = adapter(undefined, held);
    const active = { is_active: true, repo_root: "/repo", branch: null, pr_number: null, remote: null };
    const raw = {
      review_bucket_er_dir: "/unstaged",
      branch: "feature",
      tabs: [active],
      agent_commands: [],
      agent_log: [],
    } as unknown as PageView;
    await tasks.refreshLogs(raw);
    expect([...logs.keys()].sort()).toEqual(["review:1", "tour:2"]);
    const shown = tasks.overlay(raw);
    expect(shown.agent_commands?.map((c) => c.name)).toEqual(["review", "tour"]);
    expect(shown.agent_commands?.[0]).toMatchObject({ started_at_ms: 1, finished_at_ms: null });
    expect(shown.agent_log?.map((l) => l.text)).toEqual(["host", "host"]);
    const elsewhere = tasks.overlay({ ...raw, tabs: [{ ...active, branch: "other" }] } as unknown as PageView);
    expect(elsewhere.agent_commands).toEqual([]);
  });

  it("gives an agent command the finish time its task carries", () => {
    const done = { ...TASK, status: "done", started_at_ms: 1_000, finished_at_ms: 4_000 };
    const { tasks } = adapter(undefined, { ...HELD, tasks: [done] } as Resource);
    const raw = {
      tabs: [{ is_active: true, repo_root: "/repo", branch: "feature", pr_number: null, remote: null }],
      branch: "feature",
    } as unknown as PageView;
    expect(tasks.overlay(raw).agent_commands).toEqual([
      { name: "review", status: "done", error: null, started_at_ms: 1_000, finished_at_ms: 4_000 },
    ]);
  });

  it("drops the log of a task jobs no longer lists", async () => {
    const logs = new Map([["gone:7", [{ command_name: "review", source: "stdout", text: "old" }]]]);
    const { tasks } = adapter(logs);
    await tasks.refreshLogs(null);
    expect(logs.has("gone:7")).toBe(false);
  });

  it("shows no toast of its own for a routed run: the host's notice is its one message", async () => {
    const { tasks, toasts } = adapter();
    await tasks.route("run_ai_review", { scope: "branch" });
    await tasks.route("run_ai_triage_review", { scope: "branch" });
    await tasks.route("run_ai_expert_review", { scope: "branch", expertId: "security" });
    expect(toasts).toEqual([]);
  });

  const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

  it("reads a task's log once on open, and on each refresh while it runs", async () => {
    const live = adapter();
    const stop = live.tasks.follow("review:1", true, () => {});
    await settle();
    expect(live.fetched).toHaveLength(1);
    await live.tasks.refreshLogs(null);
    expect(live.fetched).toHaveLength(2);
    stop();
    await live.tasks.refreshLogs(null);
    expect(live.fetched).toHaveLength(2);

    const hostTask = adapter();
    const shown: string[] = [];
    hostTask.tasks.follow("review:1", false, (lines) => shown.push(...lines.map((l) => l.text)));
    await settle();
    await hostTask.tasks.refreshLogs(null);
    expect(hostTask.fetched).toEqual([{ kind: "task_log", id: "review:1" }]);
    expect(shown).toEqual(["host"]);
  });

  it("keeps the held lines when a task that is not live comes back empty", async () => {
    const held = [{ command_name: "review", source: "stdout", text: "kept" }];
    const { tasks, logs } = adapter(new Map([["review:1", held]]), HELD, TAB, []);
    const shown: string[][] = [];
    tasks.follow("review:1", false, (lines) => shown.push(lines.map((l) => l.text)));
    await settle();
    expect(shown).toEqual([["kept"]]);
    expect(logs.get("review:1")).toEqual(held);
  });

  it("reads a followed, painted task once per refresh and shows what the cache holds at once", async () => {
    const { tasks, fetched } = adapter();
    const active = { is_active: true, repo_root: "/repo", branch: null, pr_number: null, remote: null };
    const view = { review_bucket_er_dir: "/unstaged", branch: "feature", tabs: [active] } as unknown as PageView;
    await tasks.refreshLogs(view);
    const shown: string[] = [];
    tasks.follow("review:1", true, (lines) => shown.push(...lines.map((l) => l.text)));
    expect(shown).toEqual(["host"]);
    await settle();
    const before = fetched.length;
    await tasks.refreshLogs(view);
    expect(fetched).toHaveLength(before + 1);
  });
});

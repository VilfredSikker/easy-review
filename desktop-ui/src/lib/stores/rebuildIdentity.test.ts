import { describe, expect, it } from "bun:test";
import type { FileRow } from "$lib/protocol/generated/FileRow";
import type { Hunk } from "$lib/protocol/generated/Hunk";
import type { Project } from "$lib/protocol/generated/Project";
import type { Prs } from "$lib/protocol/generated/Prs";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabDiff } from "$lib/protocol/generated/TabDiff";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import type { Branches } from "$lib/protocol/generated/Branches";
import type { PageView, TabSummary, ThreadView } from "$lib/pageTypes";
import { AnnotationsAdapter, JOBS, annotationsKey, uiRows } from "./annotationsAdapter";
import type { PendingPaint } from "./annotationWrites";
import type { UiAnnotation } from "$lib/protocol/generated/UiAnnotation";
import { DiffAdapter, diffKey, fileFromRow, type HunkSource } from "./diffAdapter";
import { ProjectRows } from "./projectsAdapter";
import { PR_CACHE_TTL_MS } from "./prsAdapter";
import { resourceKeyId } from "./resourceStore";
import { ReviewedAdapter, reviewedKey } from "./reviewedAdapter";
import { TasksAdapter } from "./tasksAdapter";

const TAB = 2;

function held(values: [ResourceKey, Resource][]) {
  const map = new Map(values.map(([key, value]) => [resourceKeyId(key), { key, version: 1, value }]));
  return {
    set(key: ResourceKey, value: Resource) {
      map.set(resourceKeyId(key), { key, version: 1, value });
    },
    get: (key: ResourceKey): Versioned<Resource> | undefined => map.get(resourceKeyId(key)),
    send: () => Promise.reject(new Error("unused")),
    whenAt: () => Promise.resolve(),
  };
}

function row(path: string, cache_key: string): FileRow {
  return {
    path, status: "modified", old_path: null, similarity: null, kind: "production", additions: 1, deletions: 1,
    finding_count: 0, comment_count: 0, question_count: 0, reviewed: false, compacted: false, is_lazy_stub: false,
    risk: null, risk_tier: "ai", risk_rule: null, source_index: 0, cache_key, preview_key: "",
  } as FileRow;
}

const zero = { files: 0, additions: 0, deletions: 0 };

function tabDiff(files: FileRow[]): TabDiff {
  return {
    mode: "branch", branch: "feature", base: "main", files, total_count: files.length,
    diff_stats: { total: zero, code: zero }, filter: null, filter_suggestions: [], preview_context_key: "",
    review_bucket_er_dir: "", local_branch: null, local_branch_checked_out: false, unstaged_stat: zero,
    staged_stat: zero, built_from_head_oid: null, pr_diff_head_oid: null, base_behind: null,
    local_branch_divergence: null, load_error: null, commits: [], selected_commit_sha: null,
  };
}

const hunks = (n: number): Hunk[] =>
  [{ header: "@@ -1,9 +1,9 @@", old_start: 1, old_count: 9, new_start: 1, new_count: 9, lines: [{ text: String(n) }] }] as unknown as Hunk[];

const thread = (id: string, file: string): ThreadView => ({ id, file, line: 2, side: "RIGHT", replies: [] }) as unknown as ThreadView;

const raw = { files: [] } as unknown as PageView;

describe("DiffAdapter.overlay keeps unchanged files", () => {
  function setup() {
    const wire = tabDiff([row("a.rs", "ha"), row("b.rs", "hb"), row("c.rs", "hc")]);
    const store = held([[diffKey(TAB), { kind: "diff", ...wire } as Resource]]);
    const cached = new Map<string, Hunk[]>([["ha", hunks(1)], ["hb", hunks(2)]]);
    let threads: ThreadView[] = [thread("t1", "a.rs"), thread("t2", "b.rs")];
    const source: HunkSource = { get: (hash) => cached.get(hash), threads: () => threads };
    const adapter = new DiffAdapter({ store, activeKey: () => TAB, keyAt: () => TAB, prHead: () => null, hunks: source });
    return { adapter, cached, setThreads: (next: ThreadView[]) => (threads = next) };
  }

  it("returns the same file objects when nothing moved", () => {
    const { adapter } = setup();
    const first = adapter.overlay(raw).files;
    const second = adapter.overlay(raw).files;
    first.forEach((file, i) => expect(second[i]).toBe(file));
  });

  it("replaces only the file whose hunks arrived", () => {
    const { adapter, cached } = setup();
    const first = adapter.overlay(raw).files;
    cached.set("hc", hunks(3));
    const second = adapter.overlay(raw).files;
    expect(second[0]).toBe(first[0]);
    expect(second[1]).toBe(first[1]);
    expect(second[2]).not.toBe(first[2]);
    expect(second[2].is_lazy_stub).toBe(false);
    expect(second[2].hunks).toHaveLength(1);
  });

  it("replaces only the file whose threads moved when the thread list is rebuilt", () => {
    const { adapter, setThreads } = setup();
    const [a, b] = [thread("t1", "a.rs"), thread("t2", "b.rs")];
    setThreads([a, b]);
    const first = adapter.overlay(raw).files;
    setThreads([a, { ...b, replies: [{ id: "r" }] } as unknown as ThreadView]);
    const second = adapter.overlay(raw).files;
    expect(second[0]).toBe(first[0]);
    expect(second[0].hunks).toBe(first[0].hunks);
    expect(second[1]).not.toBe(first[1]);
    expect(second[1].hunks[0].threads[0].replies).toHaveLength(1);
  });

  it("maps one wire row to one file", () => {
    const wire = row("x.rs", "hx");
    expect(fileFromRow(wire)).toBe(fileFromRow(wire));
    expect(fileFromRow({ ...wire })).not.toBe(fileFromRow(wire));
  });
});

describe("ReviewedAdapter.overlay keeps unchanged files", () => {
  it("reuses each file and its reviewed copy across rebuilds, and follows a new mark", () => {
    const store = held([[reviewedKey(TAB), { kind: "reviewed", paths: ["a.rs"], reviewed_count: 1, total_count: 2, view: null } as unknown as Resource]]);
    const adapter = new ReviewedAdapter({ store, activeKey: () => TAB, rowsHeld: () => true });
    const snap = { files: [{ path: "a.rs", reviewed: false }, { path: "b.rs", reviewed: false }] } as unknown as PageView;
    const first = adapter.overlay(snap).files;
    const second = adapter.overlay(snap).files;
    expect(first[0].reviewed).toBe(true);
    expect(second[0]).toBe(first[0]);
    expect(second[1]).toBe(snap.files[1]);
    store.set(reviewedKey(TAB), { kind: "reviewed", paths: ["a.rs", "b.rs"], reviewed_count: 2, total_count: 2, view: null } as unknown as Resource);
    const third = adapter.overlay(snap).files;
    expect(third[0]).toBe(first[0]);
    expect(third[1].reviewed).toBe(true);
  });
});

describe("AnnotationsAdapter keeps the AI slice", () => {
  const ai = {
    threads: [thread("q-1", "a.rs")], findings: [], resolved_findings: [], dropped_findings: [], high: 0,
  };
  const annotations = { kind: "annotations", ai, tour: null, other_bucket: null, view: null } as unknown as Resource;
  const jobs = (replies: { target: string; ai_action: string | null; started_at_ms: number }[]) =>
    ({ kind: "jobs", ai_replies: replies, arena_runs: [], review_flows: [], tasks: [], triage: [] }) as unknown as Resource;

  it("returns the same threads and ai while the inputs hold", () => {
    const store = held([[annotationsKey(TAB), annotations], [JOBS, jobs([])]]);
    const adapter = new AnnotationsAdapter({ store, activeKey: () => TAB, paints: () => [] });
    expect(adapter.threads()).toBe(adapter.threads() as ThreadView[]);
    expect(adapter.overlay(raw).ai).toBe(adapter.overlay(raw).ai);
  });

  it("keeps the ai when a jobs push joins nothing, and follows a reply that joins", () => {
    const store = held([[annotationsKey(TAB), annotations], [JOBS, jobs([])]]);
    const adapter = new AnnotationsAdapter({ store, activeKey: () => TAB, paints: () => [] });
    const first = adapter.overlay(raw).ai;
    store.set(JOBS, jobs([{ target: "elsewhere", ai_action: null, started_at_ms: 1 }]));
    expect(adapter.overlay(raw).ai).toBe(first);
    store.set(JOBS, jobs([{ target: "q-1", ai_action: null, started_at_ms: 1 }]));
    const joined = adapter.overlay(raw).ai;
    expect(joined).not.toBe(first);
    expect(joined.threads[0].replies).toHaveLength(1);
  });
});

describe("AnnotationsAdapter memo keys", () => {
  const wireAi = (id: string) => ({ threads: [thread(id, "a.rs")], findings: [], resolved_findings: [], dropped_findings: [], high: 0 });
  const annotationsOf = (id: string) => ({ kind: "annotations", ai: wireAi(id), tour: null, other_bucket: null, view: null }) as unknown as Resource;
  const noJobs = { kind: "jobs", ai_replies: [], arena_runs: [], review_flows: [], tasks: [], triage: [] } as unknown as Resource;

  it("follows a new annotations push while jobs and paints hold", () => {
    const store = held([[annotationsKey(TAB), annotationsOf("q-1")], [JOBS, noJobs]]);
    const paints: PendingPaint[] = [];
    const adapter = new AnnotationsAdapter({ store, activeKey: () => TAB, paints: () => paints });
    expect(adapter.threads()?.map((t) => t.id)).toEqual(["q-1"]);
    store.set(annotationsKey(TAB), annotationsOf("q-2"));
    expect(adapter.threads()?.map((t) => t.id)).toEqual(["q-2"]);
    expect(adapter.overlay(raw).ai.threads.map((t) => t.id)).toEqual(["q-2"]);
  });

  it("follows a paint added while the wire and jobs hold", () => {
    const store = held([[annotationsKey(TAB), annotationsOf("q-1")], [JOBS, noJobs]]);
    let paints: PendingPaint[] = [];
    const adapter = new AnnotationsAdapter({ store, activeKey: () => TAB, paints: () => [...paints] });
    const first = adapter.overlay(raw).ai;
    paints = [{ threads: [thread("c-9", "b.rs")], replies: [], hidden: [] }];
    const painted = adapter.overlay(raw).ai;
    expect(painted).not.toBe(first);
    expect(painted.threads.map((t) => t.id)).toEqual(["q-1", "c-9"]);
    expect(adapter.overlay(raw).ai).toBe(painted);
  });
});

describe("uiRows", () => {
  const wire = (id: string) => [{ id, dom_context_json: null }] as unknown as UiAnnotation[];

  it("parses the same rows once and new rows again", () => {
    const rows = wire("u-1");
    expect(uiRows(rows)).toBe(uiRows(rows));
    const next = uiRows(wire("u-2"));
    expect(next).not.toBe(uiRows(rows));
    expect(next[0].id).toBe("u-2");
  });
});

describe("TasksAdapter.refreshLogs", () => {
  it("sets a running task's log only when its lines changed", async () => {
    const task = {
      id: "review:1", kind: "review", label: "", target_label: "", scope: "branch", repo_root: "/repo",
      branch_label: "feature", pr_number: null, remote_repo: null, er_dir: "", status: "running", error: null,
      started_at_ms: 1, finished_at_ms: null,
    };
    const store = held([[JOBS, { kind: "jobs", ai_replies: [], arena_runs: [], review_flows: [], tasks: [task], triage: [] } as unknown as Resource]]);
    let text = "one";
    const sets: string[] = [];
    const logs = new (class extends Map<string, { command_name: string; source: string; text: string }[]> {
      override set(key: string, value: { command_name: string; source: string; text: string }[]) {
        sets.push(key);
        return super.set(key, value);
      }
    })();
    const adapter = new TasksAdapter({
      store,
      activeKey: () => TAB,
      logs,
      client: {
        fetch: async (keys: ResourceKey[]) =>
          keys.map((key) => ({ key, version: 0, value: { kind: "task_log", lines: [{ command_name: "review", source: "stdout", text }] } as Resource })),
      },
    });
    const view = {
      tabs: [{ idx: 0, is_active: true, kind: "working", repo_root: "/repo", branch: "feature", pr_number: null, remote: null }],
      active_tab: 0,
      branch: "feature",
      mode: "branch",
    } as unknown as PageView;
    await adapter.refreshLogs(view);
    await adapter.refreshLogs(view);
    await adapter.refreshLogs(view);
    expect(sets).toEqual(["review:1"]);
    text = "two";
    await adapter.refreshLogs(view);
    expect(sets).toEqual(["review:1", "review:1"]);
    expect(logs.get("review:1")?.[0].text).toBe("two");
  });

  it("returns the same task list while jobs holds the same rows", () => {
    const store = held([[JOBS, { kind: "jobs", ai_replies: [], arena_runs: [], review_flows: [], tasks: [], triage: [] } as unknown as Resource]]);
    const adapter = new TasksAdapter({ store, activeKey: () => TAB, logs: new Map(), client: { fetch: async () => [] } });
    expect(adapter.tasks()).toBe(adapter.tasks() as never);
  });

  it("returns new snapshots when a jobs push brings new rows", () => {
    const jobs = (ids: string[]) =>
      ({ kind: "jobs", ai_replies: [], arena_runs: [], review_flows: [], tasks: ids.map((id) => ({ id, status: "running" })), triage: [] }) as unknown as Resource;
    const store = held([[JOBS, jobs(["a"])]]);
    const adapter = new TasksAdapter({ store, activeKey: () => TAB, logs: new Map(), client: { fetch: async () => [] } });
    const first = adapter.tasks();
    store.set(JOBS, jobs(["a", "b"]));
    const next = adapter.tasks();
    expect(next).not.toBe(first);
    expect(next?.map((t) => t.id)).toEqual(["a", "b"]);
  });
});

describe("ProjectRows", () => {
  const project = (id: string, remote: string | null): Project =>
    ({ id, name: id, rootPath: `/src/${id}`, remote, remoteOnly: false, autoTriageMaxDiffKb: 0, reviewIgnoreGlobs: [] }) as Project;
  const prs = (fetchedAtMs: number): Prs =>
    ({ rows: [], fetchedAtMs, projects: [{ project: "a", mine: [], toReview: [], recentlyMerged: [], saved: [], recent: [], dismissed: [] }] }) as unknown as Prs;
  const wire = [project("a", "acme/a"), project("b", null)];
  const noBranches = () => undefined;

  it("returns the same list while its inputs hold, and the same rows as time passes inside the TTL", () => {
    const rows = new ProjectRows();
    const list = prs(0);
    const first = rows.read(wire, noBranches, () => list, null, 1_000);
    expect(rows.read(wire, noBranches, () => list, null, 1_000)).toBe(first);
    expect(rows.read(wire, noBranches, () => list, null, 31_000)).toBe(first);
  });

  it("follows the stale flip and the age while stale, and keeps the untouched project", () => {
    const rows = new ProjectRows();
    const list = prs(0);
    const first = rows.read(wire, noBranches, () => list, null, 1_000);
    const stale = rows.read(wire, noBranches, () => list, null, PR_CACHE_TTL_MS + 1);
    expect(stale).not.toBe(first);
    expect(stale[0].pr_cache_stale).toBe(true);
    expect(stale[1]).toBe(first[1]);
    const older = rows.read(wire, noBranches, () => list, null, PR_CACHE_TTL_MS + 30_001);
    expect(older[0].pr_cache_age_ms).toBe(PR_CACHE_TTL_MS + 30_001);
  });

  const branchesOf = (current: string, names: string[]) =>
    ({ currentBranch: current, localBranches: names.map((name) => ({ name, upstream: null, isMerged: false, worktreePath: null, prNumber: null })), autoBranches: [] }) as unknown as Branches;
  const activeTab = (repo_root: string, branch: string | null) => ({ is_active: true, repo_root, branch, remote: null }) as unknown as TabSummary;

  it("follows a branches push", () => {
    const rows = new ProjectRows();
    const list = prs(0);
    const first = rows.read(wire, () => branchesOf("main", ["main"]), () => list, null, 1_000);
    const next = rows.read(wire, () => branchesOf("main", ["main", "feature"]), () => list, null, 1_000);
    expect(next[0]).not.toBe(first[0]);
    expect(next[0].local_branches.map((b) => b.name)).toEqual(["main", "feature"]);
  });

  it("follows the active branch moving on the active project", () => {
    const rows = new ProjectRows();
    const list = prs(0);
    const branches = branchesOf("main", ["main", "feature"]);
    const first = rows.read(wire, () => branches, () => list, activeTab("/src/a", "main"), 1_000);
    expect(first[0].local_branches.find((b) => b.is_current)?.name).toBe("main");
    const next = rows.read(wire, () => branches, () => list, activeTab("/src/a", "feature"), 1_000);
    expect(next[0].local_branches.find((b) => b.is_current)?.name).toBe("feature");
    expect(next[1]).toBe(first[1]);
  });

  it("follows a project becoming active and inactive", () => {
    const rows = new ProjectRows();
    const list = prs(0);
    const first = rows.read(wire, noBranches, () => list, activeTab("/src/b", null), 1_000);
    expect(first.map((p) => p.is_active)).toEqual([false, true]);
    const next = rows.read(wire, noBranches, () => list, activeTab("/src/a", null), 1_000);
    expect(next.map((p) => p.is_active)).toEqual([true, false]);
  });

  it("rebuilds a project whose PR list moved", () => {
    const rows = new ProjectRows();
    const first = rows.read(wire, noBranches, () => prs(0), null, 1_000);
    const next = rows.read(wire, noBranches, () => prs(0), null, 1_000);
    expect(next[0]).not.toBe(first[0]);
    expect(next[1]).toBe(first[1]);
  });
});

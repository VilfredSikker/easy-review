import "../../src/app.css";
import type { ResourceKey } from "../../src/lib/protocol/generated/ResourceKey";
import { hunksOf, rowOf, type Harness, type Scenario, type ScenarioFile } from "./scenario";

type Handler = (event: { event: string; id: number; payload: unknown }) => void;

const scenario = Reflect.get(window, "scenario") as Scenario;
const callbacks = new Map<number, Handler>();
const versions = new Map<string, number>();
let nextId = 1;
let active = 1;
let runStatus: "queued" | "complete" = "queued";
let accepted = 0;
const requests: string[][] = [];
const requestTasks: number[] = [];
let task = 0;
setInterval(() => (task += 1), 0);
let gate: { opened: Promise<void>; open: () => void } | null = null;

function tabs() {
  return Object.keys(scenario.tabs).map((key) => ({
    key: Number(key), kind: "branch", label: `t${key}`, repo_root: `/r${key}`, branch: `b${key}`,
    pr_number: null, remote: null, live_branch: null, change_token: "x",
  }));
}

function diff(tab: number) {
  const files = scenario.tabs[tab];
  const stat = { files: 0, additions: 0, deletions: 0 };
  return {
    kind: "diff", mode: "branch", branch: `b${tab}`, base: "main", files: files.map(rowOf), total_count: files.length,
    diff_stats: { additions: 0, deletions: 0 }, filter: null, filter_suggestions: [], preview_context_key: "",
    review_bucket_er_dir: "", local_branch: null, local_branch_checked_out: false, unstaged_stat: stat, staged_stat: stat,
    built_from_head_oid: null, pr_diff_head_oid: null, base_behind: null, local_branch_divergence: null, load_error: null,
    commits: [], selected_commit_sha: null,
  };
}

const run = () => ({
  run: {
    id: "run-1", status: runStatus, findings: [], rounds: [],
    config: { reviewers: [{ provider_id: "p", model_id: "m" }], rounds: 1, scope: "branch", run_kind: "agent", agent_kind: "security" },
    reviewers: [{ id: "r1", name: "Security" }],
  },
});

function read(key: ResourceKey): unknown {
  switch (key.kind) {
    case "tabs":
      return { kind: "tabs", tabs: tabs(), active };
    case "diff":
      return diff(key.tab);
    case "hunks": {
      const file = scenario.tabs[key.tab].find((f) => f.hash === key.hash);
      return file && { kind: "hunks", hash: key.hash, hunks: hunksOf(file) };
    }
    case "jobs":
      return {
        kind: "jobs", ai_replies: [], review_flows: [], tasks: [], triage: [], pr_list_refresh: false,
        arena_runs: [{ run_id: "run-1", er_dir: "", status: runStatus, progress: { round: 1, total_rounds: 1, phase: "", thinking: [], done: [] } }],
      };
    case "arena_run":
      return { kind: "arena_run", json: JSON.stringify(run()) };
    case "arena_runs":
      return { kind: "arena_runs", runs: [] };
    default:
      return undefined;
  }
}

async function fetchKeys(keys: ResourceKey[]) {
  const hashes = keys.flatMap((key) => (key.kind === "hunks" ? [key.hash] : []));
  if (hashes.length > 0) {
    requests.push(hashes);
    requestTasks.push(task);
    await gate?.opened;
    const refused = hashes.find((hash) => scenario.refused?.includes(hash));
    if (refused) throw Object.assign(new Error(`refused ${refused}`), { kind: "internal" });
  }
  return keys.flatMap((key) => {
    const value = read(key);
    return value ? [{ key, version: versions.get(key.kind) ?? 1, value }] : [];
  });
}

Object.assign(window, {
  __TAURI_INTERNALS__: {
    transformCallback(cb: Handler) {
      const id = nextId++;
      callbacks.set(id, cb);
      return id;
    },
    unregisterCallback: (id: number) => callbacks.delete(id),
    convertFileSrc: (path: string) => path,
    async invoke(cmd: string, args: { keys?: ResourceKey[]; command?: { kind: string } }) {
      if (cmd === "er_fetch") return fetchKeys(args.keys ?? []);
      if (cmd === "er_versions") return (args.keys ?? []).map((key) => versions.get(key.kind) ?? 1);
      if (cmd === "er_send") {
        if (args.command?.kind === "arena_accept_findings") accepted += 1;
        return { changed: [], created: args.command?.kind === "arena_start" ? "run-1" : "0" };
      }
      return null;
    },
  },
  __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
});

const [{ mount }, { default: FlatDiffView }, { default: TestContexts }, { DiffLists }, { resources }, { arena }, { aiReviewFilter }, { visibility }] =
  await Promise.all([
    import("svelte"),
    import("$lib/components/FlatDiffView.svelte"),
    import("$lib/testing/TestContexts.svelte"),
    import("$lib/diffList/diffLists.svelte"),
    import("$lib/stores/resourceStore"),
    import("$lib/stores/arena.svelte"),
    import("$lib/stores/aiReviewFilter.svelte"),
    import("./visibility.svelte"),
  ]);
const lists = new DiffLists();
const refHighlight = lists.list("diff").highlight;

function push(kind: string, key: ResourceKey) {
  const version = (versions.get(kind) ?? 1) + 1;
  versions.set(kind, version);
  resources.applyChanges([{ key, version }]);
}

const harness: Harness = {
  requests,
  requestTasks,
  accepted: () => accepted,
  hold() {
    let open = () => {};
    gate = { opened: new Promise<void>((resolve) => (open = resolve)), open: () => open() };
  },
  release() {
    gate?.open();
    gate = null;
  },
  async activate(tab) {
    active = tab;
    push("tabs", { kind: "tabs" });
    await new Promise((resolve) => setTimeout(resolve, 100));
  },
  setFiles(tab: number, files: ScenarioFile[]) {
    scenario.tabs[tab] = files;
    push("diff", { kind: "diff", tab });
  },
  search(query) {
    refHighlight.openSearch();
    refHighlight.setQuery(query);
  },
  usages(identifier) {
    refHighlight.openUsages(identifier, { x: 100, y: 100 });
  },
  startReview: () => arena.startRun({ reviewers: [{ provider_id: "p", model_id: "m" }], scope: "branch", rounds: 1 }),
  finishReview() {
    runStatus = "complete";
    push("jobs", { kind: "jobs" });
    arena.onRevision();
  },
  reviewerFilter: () => aiReviewFilter.filter,
  show(shown) {
    visibility.shown = shown;
  },
};

const target = document.getElementById("app");
if (!target) throw new Error("no #app");
mount(TestContexts, {
  target,
  props: { lists, component: FlatDiffView, visible: () => visibility.shown, keys: [{ kind: "diff", tab: 1 }] },
});
Object.assign(window, { harness });

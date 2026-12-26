import "../../src/app.css";
import type { ResourceKey } from "../../src/lib/protocol/generated/ResourceKey";

type Handler = (event: { event: string; id: number; payload: unknown }) => void;

const callbacks = new Map<number, Handler>();
const versions = new Map<string, number>();
let nextId = 1;
let mode = "branch";
let refuse = false;
let gate: { opened: Promise<void>; open: () => void } | null = null;
const frames: { selected: string | null; tourEmpty: boolean; flatDiff: boolean }[] = [];

const stat = { files: 0, additions: 0, deletions: 0 };
const file = {
  path: "src/ledger.js", status: "added", old_path: null, similarity: null, kind: "text", additions: 1, deletions: 0,
  reviewed: false, compacted: false, risk: null, risk_tier: "", risk_rule: null, finding_count: 0, comment_count: 0,
  question_count: 0, is_lazy_stub: true, source_index: 0, cache_key: "hash-ledger", preview_key: "hash-ledger",
};

function read(key: ResourceKey): unknown {
  switch (key.kind) {
    case "tabs":
      return {
        kind: "tabs", active: 1,
        tabs: [{ key: 1, kind: "branch", label: "northwind", repo_root: "/northwind", branch: "ledger", pr_number: null, remote: null, live_branch: null, change_token: "x" }],
      };
    case "diff":
      return {
        kind: "diff", mode, branch: "ledger", base: "main", files: [file], total_count: 1,
        diff_stats: { additions: 1, deletions: 0 }, filter: null, filter_suggestions: [], preview_context_key: "",
        review_bucket_er_dir: "", local_branch: null, local_branch_checked_out: false, unstaged_stat: stat, staged_stat: stat,
        built_from_head_oid: null, pr_diff_head_oid: null, base_behind: null, local_branch_divergence: null, load_error: null,
        commits: [], selected_commit_sha: null,
      };
    case "hunks":
      return {
        kind: "hunks", hash: key.hash,
        hunks: [{ header: "@@ -0,0 +1,1 @@", old_start: 0, old_count: 0, new_start: 1, new_count: 1, lines: [{ old_num: null, new_num: 1, kind: "add", text: "const ledger = 1;" }] }],
      };
    default:
      return undefined;
  }
}

async function fetchKeys(keys: ResourceKey[]) {
  return keys.flatMap((key) => {
    const value = read(key);
    return value ? [{ key, version: versions.get(key.kind) ?? 1, value }] : [];
  });
}

async function send(command: { kind: string; mode?: string }) {
  if (command.kind !== "set_diff_mode") return { changed: [], created: "0" };
  await gate?.opened;
  if (refuse) throw Object.assign(new Error("ledger tour refused"), { kind: "internal" });
  mode = command.mode === "pr_diff" ? "pr" : String(command.mode);
  const version = (versions.get("diff") ?? 1) + 1;
  versions.set("diff", version);
  return { changed: [{ key: { kind: "diff", tab: 1 }, version }], created: "0" };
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
    async invoke(cmd: string, args: { keys?: ResourceKey[]; command?: { kind: string; mode?: string } }) {
      if (cmd === "er_fetch") return fetchKeys(args.keys ?? []);
      if (cmd === "er_versions") return (args.keys ?? []).map((key) => versions.get(key.kind) ?? 1);
      if (cmd === "er_send" && args.command) return send(args.command);
      return null;
    },
  },
  __TAURI_EVENT_PLUGIN_INTERNALS__: { unregisterListener() {} },
});

const visible = (selector: string) => {
  const el = document.querySelector(selector);
  if (!(el instanceof HTMLElement)) return false;
  return el.checkVisibility({ visibilityProperty: true, contentVisibilityAuto: true } as CheckVisibilityOptions);
};

(function watch() {
  frames.push({
    selected: document.querySelector('[data-testid^="view-tab-"][aria-selected="true"]')?.getAttribute("data-testid")?.slice(9) ?? null,
    tourEmpty: visible('[data-testid="tour-empty"]'),
    flatDiff: visible('[data-row-idx]'),
  });
  requestAnimationFrame(watch);
})();

const [{ mount }, { default: App }, { resources }] = await Promise.all([
  import("svelte"),
  import("../../src/App.svelte"),
  import("../../src/lib/stores/resourceStore"),
]);

const target = document.getElementById("app");
if (!target) throw new Error("no #app");
void resources.start();
mount(App, { target });

Object.assign(window, {
  harness: {
    frames,
    mode: () => mode,
    hold() {
      let open = () => {};
      gate = { opened: new Promise<void>((resolve) => (open = resolve)), open: () => open() };
    },
    refuse() {
      refuse = true;
    },
    release() {
      gate?.open();
      gate = null;
    },
  },
});

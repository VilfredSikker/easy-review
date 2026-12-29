import type { Command } from "$lib/protocol/generated/Command";
import type { FileRow } from "$lib/protocol/generated/FileRow";
import type { PrRow } from "$lib/protocol/generated/PrRow";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { TabDiff } from "$lib/protocol/generated/TabDiff";
import type { TabKey } from "$lib/protocol/generated/TabKey";
import type { BaseBehind } from "$lib/protocol/generated/BaseBehind";
import type { Hunk } from "$lib/protocol/generated/Hunk";
import type { PageView, DiffStale, FileView, ThreadView } from "$lib/pageTypes";
import { joinedHunks, threadsOn } from "$lib/threadJoin";
import { profileStart } from "$lib/perf/span";
import type { ResourceStore } from "./resourceStore";

export type DiffSlice = Pick<
  PageView,
  | "files"
  | "mode"
  | "branch"
  | "base"
  | "total_count"
  | "diff_stats"
  | "filter"
  | "filter_unread"
  | "filter_suggestions"
  | "preview_context_key"
  | "review_bucket_er_dir"
  | "local_branch"
  | "local_branch_checked_out"
  | "unstaged_stat"
  | "staged_stat"
  | "diff_stale"
  | "pr_diff_head_oid"
  | "built_from_head_oid"
  | "local_branch_divergence"
  | "commits"
  | "selected_commit_sha"
>;

export function diffKey(tab: TabKey): ResourceKey {
  return { kind: "diff", tab };
}

const EMPTY: DiffSlice = {
  files: [],
  mode: "branch",
  branch: "",
  base: "",
  total_count: 0,
  diff_stats: { total: { files: 0, additions: 0, deletions: 0 }, code: { files: 0, additions: 0, deletions: 0 } },
  filter: null,
  filter_suggestions: [],
  preview_context_key: "",
  review_bucket_er_dir: "",
  local_branch: null,
  local_branch_checked_out: false,
  unstaged_stat: { files: 0, additions: 0, deletions: 0 },
  staged_stat: { files: 0, additions: 0, deletions: 0 },
  diff_stale: undefined,
  pr_diff_head_oid: null,
  built_from_head_oid: null,
  local_branch_divergence: undefined,
  commits: [],
  selected_commit_sha: null,
};

const fromRow = new WeakMap<FileRow, FileView>();

export function fileFromRow(row: FileRow): FileView {
  const held = fromRow.get(row);
  if (held) return held;
  const file = { ...row, status: row.status as FileView["status"], hunks: [] } as FileView;
  fromRow.set(row, file);
  return file;
}

export interface HunkSource {
  get: (hash: string) => Hunk[] | undefined;
  threads: () => readonly ThreadView[];
}

const NO_THREADS: readonly ThreadView[] = [];
const laid = new WeakMap<FileView, { held: readonly Hunk[] | undefined; threads: readonly ThreadView[]; file: FileView }>();

function laidFile(row: FileView, held: readonly Hunk[] | undefined, threads: readonly ThreadView[]): FileView {
  const fileThreads = held ? threadsOn(threads, row.path) : NO_THREADS;
  const memo = laid.get(row);
  if (memo && memo.held === held && memo.threads === fileThreads) return memo.file;
  const file = held
    ? { ...row, is_lazy_stub: false, hunks: joinedHunks(held, fileThreads) }
    : { ...row, is_lazy_stub: row.additions + row.deletions > 0 };
  laid.set(row, { held, threads: fileThreads, file });
  return file;
}

export function overlaySnapshot(raw: PageView, slice: DiffSlice, hunks?: HunkSource): PageView {
  const threads = hunks?.threads() ?? NO_THREADS;
  const files = slice.files.map((row) => (row.compacted ? row : laidFile(row, hunks?.get(row.cache_key), threads)));
  return { ...raw, ...slice, files };
}

export function prStale(builtFrom: string | null, latest: string | null): DiffStale | undefined {
  if (!builtFrom || !latest || builtFrom === latest) return undefined;
  return {
    kind: "pr_head",
    message: "PR head updated on origin — Sync to refresh",
    built_from_oid: builtFrom,
    latest_oid: latest,
  };
}

export function baseStale(base: string, behind: BaseBehind | null): DiffStale | undefined {
  if (!behind) return undefined;
  const name = base.replace(/^origin\//, "");
  return {
    kind: "base",
    message: `${name} has new commits on origin — Sync to refresh`,
    built_from_oid: behind.built_from_oid,
    latest_oid: behind.latest_oid,
    ...(behind.commits_behind === null ? {} : { commits_behind: behind.commits_behind }),
  };
}

export function prListRow(
  store: Pick<ResourceStore, "get">,
  remote: string | null,
  number: number | null,
): PrRow | null {
  if (!remote || number === null) return null;
  const held = store.get({ kind: "prs", remote })?.value;
  if (held?.kind !== "prs") return null;
  return held.rows.find((row) => row.number === number) ?? null;
}

export function tabIsStale(
  store: Pick<ResourceStore, "get">,
  tab: { key: TabKey; pr_number: number | null; remote: string | null },
  isActive: boolean,
): boolean {
  const diff = store.get(diffKey(tab.key))?.value;
  const builtFrom = diff?.kind === "diff" ? diff.built_from_head_oid : null;
  if (!builtFrom) return isActive && diff?.kind === "diff" && baseStale(diff.base, diff.base_behind) !== undefined;
  const latest = prListRow(store, tab.remote, tab.pr_number)?.headOid || null;
  return prStale(builtFrom, latest) !== undefined;
}

export interface PrHead {
  head_oid: string;
  head_ref: string;
  base_ref: string;
}

export function sliceFromResource(diff: TabDiff, pr: PrHead | null): DiffSlice {
  const prStaleness = prStale(diff.built_from_head_oid, pr?.head_oid || null);
  const divergence = diff.local_branch_divergence;
  return {
    files: diff.files.map(fileFromRow),
    mode: diff.mode as DiffSlice["mode"],
    branch: diff.branch || pr?.head_ref || "",
    base: diff.base || pr?.base_ref || "",
    total_count: diff.total_count,
    diff_stats: diff.diff_stats,
    filter: diff.filter,
    filter_unread: diff.filter_unread ?? [],
    filter_suggestions: diff.filter_suggestions as DiffSlice["filter_suggestions"],
    preview_context_key: diff.preview_context_key,
    review_bucket_er_dir: diff.review_bucket_er_dir,
    local_branch: diff.local_branch,
    local_branch_checked_out: diff.local_branch_checked_out,
    unstaged_stat: diff.unstaged_stat,
    staged_stat: diff.staged_stat,
    diff_stale: diff.built_from_head_oid ? prStaleness : baseStale(diff.base, diff.base_behind),
    pr_diff_head_oid: diff.pr_diff_head_oid,
    built_from_head_oid: diff.built_from_head_oid,
    local_branch_divergence: divergence && {
      pr_head_oid: divergence.pr_head_oid,
      ...(divergence.ahead === null ? {} : { ahead: divergence.ahead }),
      unstaged_files: divergence.unstaged_files,
    },
    commits: diff.commits,
    selected_commit_sha: diff.selected_commit_sha,
  };
}

type Args = Record<string, unknown>;

export function wireDiffCommand(command: string, a: Args, tab: TabKey): Command | undefined {
  switch (command) {
    case "set_mode": {
      const prNumber = typeof a.prNumber === "number" ? a.prNumber : null;
      return { kind: "set_diff_mode", tab, mode: String(a.mode), prNumber };
    }
    case "select_commit":
      return { kind: "select_commit", tab, sha: String(a.sha) };
    case "exit_history":
      return { kind: "exit_history", tab };
    case "change_base":
      return { kind: "change_base", tab, base: String(a.branch) };
    case "set_filter":
      return { kind: "set_filter", tab, query: String(a.query ?? "") };
    case "clear_filter":
      return { kind: "set_filter", tab, query: "" };
    case "refresh_diff":
      return { kind: "refresh_diff", tab, sync: false };
    case "force_refresh_diff":
      return { kind: "refresh_diff", tab, sync: true };
    case "sync_pr":
      return { kind: "sync_pr", projectId: String(a.projectId), prNumber: Number(a.prNumber) };
    case "sync_branch":
      return { kind: "sync_branch", projectId: String(a.projectId), branch: String(a.branch) };
    case "toggle_compacted":
      if (typeof a.path !== "string") return undefined;
      return { kind: "set_file_compacted", tab, path: a.path, compacted: Boolean(a.compacted) };
    default:
      return undefined;
  }
}

interface DiffAdapterDeps {
  store: Pick<ResourceStore, "get" | "send" | "whenAt">;
  activeKey: () => TabKey | null;
  keyAt: (idx: number) => TabKey | null;
  prHead: () => PrHead | null;
  hunks?: HunkSource;
}

export class DiffAdapter {
  constructor(private readonly deps: DiffAdapterDeps) {}

  read(): DiffSlice {
    const held = this.held();
    if (!held) return EMPTY;
    return sliceFromResource(held, this.deps.prHead());
  }

  overlay(raw: PageView): PageView {
    const held = this.held();
    if (!held) return raw;
    return overlaySnapshot(raw, sliceFromResource(held, this.deps.prHead()), this.deps.hunks);
  }

  held(): TabDiff | null {
    const key = this.deps.activeKey();
    if (key === null) return null;
    const value = this.deps.store.get(diffKey(key))?.value;
    return value?.kind === "diff" ? value : null;
  }

  hashed(): boolean {
    return this.held() !== null;
  }

  get loadError(): string | null {
    return this.held()?.load_error ?? null;
  }

  get files(): FileView[] {
    return this.read().files;
  }

  async send(command: Command): Promise<void> {
    const acked = profileStart("diff_command_ack");
    let ack;
    try {
      ack = await this.deps.store.send(command);
    } catch (e) {
      acked?.({ command: command.kind, failed: 1 });
      throw new Error((e as { message?: string }).message ?? String(e), { cause: e });
    }
    acked?.({ command: command.kind, changed: ack.changed.length });
    const fetched = profileStart("diff_command_refetch");
    await Promise.all(ack.changed.map(({ key, version }) => this.deps.store.whenAt(key, version)));
    fetched?.({ command: command.kind, changed: ack.changed.length });
  }

  route(command: string, args: Args = {}): Promise<void> | null {
    const active = this.deps.activeKey();
    if (active === null) return null;
    const wire = wireDiffCommand(command, args, active);
    if (wire === undefined) return null;
    if (typeof args.tabIdx === "number" && this.deps.keyAt(args.tabIdx) !== active) return Promise.resolve();
    return this.send(wire);
  }
}

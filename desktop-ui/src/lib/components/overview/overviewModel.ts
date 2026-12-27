import type { PageView, CheckSummary, GithubStatusRecord, Pr } from "$lib/pageTypes";
import { resolveContextIdentity, resolveContextTitle } from "$lib/contextIdentity";
import { githubStatusForActiveTab } from "$lib/prUrl";
import { mergeBoxModel, type MergeBoxTone } from "$lib/prMergeBox";
import { filesByPillar } from "$lib/pillarFiles";
import { baseName } from "$lib/shortFileName";
import { reviewFlowControls } from "$lib/reviewFlow";

export interface OverviewHeader {
  title: string;
  prNumber: number | null;
  author: string | null;
  base: string;
  head: string;
  commits: number | null;
  openedAt: string | null;
}

export function overviewHeader(snap: PageView | null): OverviewHeader {
  const { title, prNumber } = resolveContextTitle(snap);
  const { branch, base } = resolveContextIdentity(snap);
  const github = snap ? githubStatusForActiveTab(snap) : null;
  const pr = snap?.pr && (prNumber == null || snap.pr.number === prNumber) ? snap.pr : null;
  return {
    title,
    prNumber,
    author: github?.author || pr?.author || null,
    base,
    head: branch,
    commits: github?.commit_count ?? snap?.commits?.length ?? null,
    openedAt: github?.created_at ?? null,
  };
}

export interface PrStatus {
  label: string;
  tone: MergeBoxTone;
}

function lowerFirst(s: string): string {
  return s ? s[0].toLowerCase() + s.slice(1) : s;
}

// ADR 0177
export function prStatus(github: GithubStatusRecord): PrStatus {
  const model = mergeBoxModel(github);
  if (model.phase === "merged") return { label: "Merged", tone: "merged" };
  if (model.phase === "closed") return { label: "Closed", tone: "muted" };
  if (github.is_draft) return { label: "Draft", tone: "muted" };
  const verdict = model.headline ? ` · ${lowerFirst(model.headline)}` : "";
  return { label: `Open${verdict}`, tone: model.tone };
}

export type CheckState = "ok" | "pend" | "fail" | "neutral";

export interface CheckRow {
  name: string;
  state: CheckState;
  detail: string;
  url: string | null;
}

export function formatDuration(secs: number): string {
  const s = Math.max(0, Math.round(secs));
  if (s < 60) return `${s}s`;
  if (s < 3600) {
    const m = Math.floor(s / 60);
    return `${m}m ${String(s % 60).padStart(2, "0")}s`;
  }
  const h = Math.floor(s / 3600);
  return `${h}h ${Math.floor((s % 3600) / 60)}m`;
}

function checkState(c: CheckSummary): CheckState {
  if (c.status === "PENDING") return "pend";
  if (c.conclusion === "SUCCESS" || c.conclusion === "pass") return "ok";
  if (c.conclusion === "FAILURE" || c.conclusion === "fail") return "fail";
  return "neutral";
}

function checkDetail(c: CheckSummary, state: CheckState): string {
  if (state === "pend") return "pending";
  if (c.duration_secs != null) return formatDuration(c.duration_secs);
  return c.description?.trim() ?? "";
}

export function checkRows(checks: readonly CheckSummary[]): CheckRow[] {
  const ORDER: Record<CheckState, number> = { fail: 0, pend: 1, ok: 2, neutral: 3 };
  return checks
    .map((c) => {
      const state = checkState(c);
      return { name: c.name, state, detail: checkDetail(c, state), url: c.url };
    })
    .sort((a, b) => ORDER[a.state] - ORDER[b.state]);
}

export function checksNotice(pr: Pick<Pr, "checks_error"> | null | undefined, checkCount: number): string | null {
  if (checkCount > 0) return null;
  const error = pr?.checks_error?.trim();
  return error ? `Checks not read: ${error}` : null;
}

export type Generator = "triage" | "review" | "tour";

export interface GeneratorState {
  id: Generator;
  at: string | null;
  busy: boolean;
  confirm?: boolean;
}

type GeneratorView = Pick<
  PageView,
  "ai" | "tour" | "background_tasks" | "tabs" | "local_branch" | "branch" | "review_flow"
>;

function taskMatches(kind: string, id: Generator): boolean {
  if (id === "review") return kind === "review" || kind.startsWith("expert:");
  return kind === id;
}

function reviewGenerator(snap: GeneratorView | null, taskBusy: boolean): GeneratorState {
  const flow = reviewFlowControls(snap?.review_flow);
  return {
    id: "review",
    at: snap?.ai?.review_created_at ?? null,
    busy: taskBusy || (flow.busy && !flow.confirm),
    confirm: flow.confirm,
  };
}

export function generatorStates(snap: GeneratorView | null): GeneratorState[] {
  const tab = snap?.tabs.find((t) => t.is_active);
  const branch = snap?.local_branch ?? snap?.branch;
  const live = (snap?.background_tasks ?? []).filter(
    (t) =>
      (t.status === "queued" || t.status === "running") &&
      t.repo_root === tab?.repo_root &&
      t.branch_label === branch,
  );
  const busy = (id: Generator) => live.some((t) => taskMatches(t.kind, id));
  return [
    { id: "triage", at: snap?.ai?.triage?.created_at ?? null, busy: busy("triage") },
    reviewGenerator(snap, busy("review")),
    { id: "tour", at: snap?.tour?.available ? (snap.tour.createdAt ?? null) : null, busy: busy("tour") },
  ];
}

export function reviewFlowCommand(
  snap: Pick<PageView, "review_flow" | "review_bucket_er_dir"> | null,
  scope: string | null,
): { command: "start_review_flow" | "confirm_review_flow"; args: Record<string, unknown> } | null {
  const erDir = snap?.review_bucket_er_dir;
  if (!scope || !erDir) return null;
  const controls = reviewFlowControls(snap?.review_flow);
  if (controls.confirm) return { command: "confirm_review_flow", args: { erDir } };
  if (controls.busy) return null;
  return { command: "start_review_flow", args: { scope, erDir } };
}

export function latestArenaRun(
  snap: Pick<PageView, "arena_runs"> | null,
): { count: number; at: string } | null {
  const runs = snap?.arena_runs ?? [];
  if (runs.length === 0) return null;
  const at = runs.map((r) => r.created_at).sort().at(-1) ?? "";
  return { count: runs.length, at };
}

export interface AsideFile {
  path: string;
  sourceIndex: number;
  name: string;
  lang: string;
  reviewed: boolean;
  renamed: boolean;
}

export interface AsideFileGroup {
  title: string | null;
  additions: number;
  deletions: number;
  files: AsideFile[];
}

export function langTag(path: string): string {
  const name = baseName(path);
  const dot = name.lastIndexOf(".");
  if (dot <= 0) return "";
  return name.slice(dot + 1).slice(0, 4).toUpperCase();
}

export function asideFileGroups(snap: Pick<PageView, "files" | "tour"> | null): AsideFileGroup[] {
  const files = snap?.files ?? [];
  if (files.length === 0) return [];
  const pillars = snap?.tour?.available ? snap.tour.pillars : [];
  const groups =
    pillars.length > 0
      ? filesByPillar(pillars, files).map((g) => ({ title: g.title as string | null, files: g.files }))
      : [{ title: null, files }];
  return groups
    .filter((g) => g.files.length > 0)
    .map((g) => ({
      title: g.title,
      additions: g.files.reduce((n, f) => n + f.additions, 0),
      deletions: g.files.reduce((n, f) => n + f.deletions, 0),
      files: g.files.map((f) => ({
        path: f.path,
        sourceIndex: f.source_index,
        name: baseName(f.path),
        lang: langTag(f.path),
        reviewed: f.reviewed,
        renamed: f.status === "renamed",
      })),
    }));
}

export function overviewGridClass(showAside: boolean): string {
  const base = "mx-auto grid grid-cols-[minmax(0,1fr)] gap-8 px-4 pb-10 pt-5 min-[880px]:px-8 min-[880px]:pb-12 min-[880px]:pt-7";
  return showAside
    ? `${base} max-w-[1760px] min-[1100px]:grid-cols-[minmax(0,1fr)_296px] min-[1100px]:gap-10 min-[1600px]:grid-cols-[minmax(0,1fr)_360px] min-[1600px]:gap-14 min-[1600px]:px-10`
    : `${base} max-w-[1240px]`;
}

export function overviewSectionInAside(section: "branch" | "triage" | "diagrams"): boolean {
  return section === "branch";
}

import type { GithubStatusSnapshot } from "$lib/types";
import { countChecks } from "$lib/checkCounts";

export type MergeMethod = "merge" | "squash" | "rebase";
export type MergeBoxTone = "ok" | "warn" | "danger" | "muted" | "merged";

export type PrActionRequest =
  | {
      kind: "merge";
      method: MergeMethod;
      auto: boolean;
      admin: boolean;
      expected_head: string;
      delete_branch: boolean;
    }
  | { kind: "disable_auto_merge" }
  | { kind: "update_branch"; rebase: boolean }
  | { kind: "close" }
  | { kind: "reopen" }
  | { kind: "mark_ready" }
  | { kind: "convert_to_draft" }
  | { kind: "delete_branch" }
  | { kind: "restore_branch" };

export type PrActionKind = PrActionRequest["kind"];

export interface MenuItem {
  action: Exclude<PrActionRequest, { kind: "merge" }>;
  label: string;
  destructive: boolean;
}

export interface MergeBoxModel {
  phase: "open" | "merged" | "closed";
  tone: MergeBoxTone;
  headline: string;
  detail: string | null;
  canWrite: boolean;
  methods: MergeMethod[];
  mergeQueue: boolean;
  merge: { enabled: boolean; auto: boolean; reason: string | null } | null;
  offerBypass: boolean;
  autoMerge: MergeMethod | null;
  updateProminent: boolean;
  offerDeleteOnMerge: boolean;
  readyPrimary: boolean;
  primaryActions: MenuItem[];
  menu: MenuItem[];
}

export const METHOD_ORDER: MergeMethod[] = ["merge", "squash", "rebase"];

export function methodLabel(method: MergeMethod): string {
  if (method === "squash") return "Squash and merge";
  if (method === "rebase") return "Rebase and merge";
  return "Create a merge commit";
}

export function mergeButtonLabel(method: MergeMethod, auto: boolean, queue = false): string {
  if (queue) return "Add to merge queue";
  if (auto) return `Enable auto-merge (${method})`;
  if (method === "merge") return "Merge pull request";
  return methodLabel(method);
}

export function allowedMethods(github: GithubStatusSnapshot): MergeMethod[] {
  const s = github.repo_merge;
  if (!s) return [...METHOD_ORDER];
  const allowed = METHOD_ORDER.filter(
    (m) =>
      (m === "merge" && s.merge_commit_allowed) ||
      (m === "squash" && s.squash_merge_allowed) ||
      (m === "rebase" && s.rebase_merge_allowed),
  );
  return allowed.length > 0 ? allowed : [...METHOD_ORDER];
}

export function pickMethod(allowed: MergeMethod[], remembered: string | null): MergeMethod {
  const hit = allowed.find((m) => m === remembered);
  return hit ?? allowed[0] ?? "merge";
}

export function canWrite(github: GithubStatusSnapshot): boolean {
  const p = github.repo_merge?.viewer_permission;
  if (!p) return true;
  return p === "ADMIN" || p === "MAINTAIN" || p === "WRITE";
}

function toMethod(raw: string | null | undefined): MergeMethod | null {
  const m = raw?.toLowerCase();
  return m === "merge" || m === "squash" || m === "rebase" ? m : null;
}

function blockedReason(github: GithubStatusSnapshot): string {
  if (github.review_decision === "CHANGES_REQUESTED") return "Changes requested";
  if (github.review_decision === "REVIEW_REQUIRED") return "Review required";
  const { fail: failing, pending } = countChecks(github.checks);
  if (failing > 0) return `${failing} check${failing === 1 ? "" : "s"} failing`;
  if (pending > 0) return "Checks have not finished";
  return "Branch protection rules are not met";
}

function branchItem(github: GithubStatusSnapshot): MenuItem | null {
  if (github.is_cross_repository) return null;
  if (github.head_branch_exists === true) {
    return { action: { kind: "delete_branch" }, label: "Delete branch", destructive: true };
  }
  if (github.head_branch_exists === false && github.head_oid) {
    return { action: { kind: "restore_branch" }, label: "Restore branch", destructive: false };
  }
  return null;
}

function branchDetail(github: GithubStatusSnapshot): string | null {
  if (github.head_branch_exists === false) return `Branch ${github.head_ref} was deleted`;
  if (github.head_branch_exists === true) return `Branch ${github.head_ref} is still on GitHub`;
  return null;
}

function finishedModel(github: GithubStatusSnapshot, base: MergeBoxModel): MergeBoxModel {
  const merged = github.state === "MERGED";
  const branch = branchItem(github);
  const primaryActions: MenuItem[] = [];
  if (!merged && github.head_branch_exists !== false) {
    primaryActions.push({ action: { kind: "reopen" }, label: "Reopen", destructive: false });
  }
  if (branch) primaryActions.push(branch);
  return {
    ...base,
    phase: merged ? "merged" : "closed",
    tone: merged ? "merged" : "danger",
    headline: merged ? "Pull request merged" : "Closed without merging",
    detail: branchDetail(github),
    primaryActions: base.canWrite ? primaryActions : [],
  };
}

function openMenu(github: GithubStatusSnapshot): MenuItem[] {
  const draftItem: MenuItem = github.is_draft
    ? { action: { kind: "mark_ready" }, label: "Ready for review", destructive: false }
    : { action: { kind: "convert_to_draft" }, label: "Convert to draft", destructive: false };
  return [
    { action: { kind: "update_branch", rebase: false }, label: "Update branch (merge)", destructive: false },
    { action: { kind: "update_branch", rebase: true }, label: "Update branch (rebase)", destructive: false },
    draftItem,
    { action: { kind: "close" }, label: "Close pull request", destructive: true },
  ];
}

function unstableDetail(github: GithubStatusSnapshot): string | null {
  const { fail: failing, pending } = countChecks(github.checks);
  if (failing > 0) return `${failing} failing`;
  if (pending > 0) return `${pending} pending`;
  return null;
}

export function mergeBoxModel(github: GithubStatusSnapshot): MergeBoxModel {
  const write = canWrite(github);
  const base: MergeBoxModel = {
    phase: "open",
    tone: "muted",
    headline: "",
    detail: null,
    canWrite: write,
    methods: github.base_has_merge_queue ? [] : allowedMethods(github),
    mergeQueue: github.base_has_merge_queue === true,
    merge: null,
    autoMerge: null,
    offerBypass: false,
    updateProminent: false,
    offerDeleteOnMerge: false,
    readyPrimary: false,
    primaryActions: [],
    menu: [],
  };
  if (github.state === "MERGED" || github.state === "CLOSED") return finishedModel(github, base);

  const menu = openMenu(github);
  const open: MergeBoxModel = {
    ...base,
    menu: write ? menu : [],
    offerDeleteOnMerge:
      write &&
      !github.is_cross_repository &&
      !github.repo_merge?.delete_branch_on_merge &&
      !github.base_has_merge_queue,
  };

  const autoMerge = toMethod(github.auto_merge_method);
  if (autoMerge) {
    return {
      ...open,
      tone: "ok",
      headline: "Auto-merge enabled",
      detail: `Merges with ${methodLabel(autoMerge).toLowerCase()} once requirements are met`,
      autoMerge,
    };
  }

  if (github.in_merge_queue) {
    return {
      ...open,
      tone: "ok",
      headline: "Queued to merge",
      detail: "GitHub merges it once the queue's checks pass",
    };
  }

  if (github.is_draft || github.merge_state_status === "DRAFT") {
    return {
      ...open,
      tone: "muted",
      headline: "This pull request is still a draft",
      detail: "Mark it ready for review to merge",
      readyPrimary: write,
    };
  }
  return mergeStateModel(github, open);
}

function mergeStateModel(github: GithubStatusSnapshot, open: MergeBoxModel): MergeBoxModel {
  const write = open.canWrite;
  const status = github.merge_state_status ?? (github.mergeable === "CONFLICTING" ? "DIRTY" : null);
  const mergeOk = { enabled: true, auto: false, reason: null };
  switch (status) {
    case "CLEAN":
    case "HAS_HOOKS":
      return { ...open, tone: "ok", headline: "Ready to merge", merge: mergeOk };
    case "UNSTABLE":
      return {
        ...open,
        tone: "warn",
        headline: "Ready to merge, with non-required checks not passing",
        detail: unstableDetail(github),
        merge: mergeOk,
      };
    case "BEHIND":
      return {
        ...open,
        tone: "warn",
        headline: "This branch is out-of-date with the base branch",
        detail: `Merge the latest changes from ${github.base_ref} into this branch`,
        updateProminent: write,
        merge: { enabled: false, auto: false, reason: "Update the branch first" },
      };
    case "DIRTY":
      return {
        ...open,
        tone: "danger",
        headline: "This branch has conflicts that must be resolved",
        detail: "Resolve them locally or on GitHub",
        merge: { enabled: false, auto: false, reason: "Resolve conflicts first" },
      };
    case "BLOCKED":
      return {
        ...open,
        tone: "warn",
        headline: "Merging is blocked",
        detail: blockedReason(github),
        merge: github.repo_merge?.auto_merge_allowed
          ? { enabled: true, auto: true, reason: null }
          : { enabled: false, auto: false, reason: "Auto-merge is not enabled for this repository" },
        offerBypass: write && github.can_bypass_rules === true && !open.mergeQueue,
      };
    default:
      return {
        ...open,
        tone: "muted",
        headline: "Checking mergeability…",
        detail: "GitHub is still computing whether this can merge",
        merge: { enabled: false, auto: false, reason: "GitHub is still checking mergeability" },
      };
  }
}

export interface MergeRequestOptions {
  auto: boolean;
  deleteBranch: boolean;
  prDiffHeadOid?: string | null;
  bypass?: boolean;
}

export function mergeRequest(
  github: GithubStatusSnapshot,
  method: MergeMethod,
  { auto, deleteBranch, prDiffHeadOid, bypass = false }: MergeRequestOptions,
): PrActionRequest {
  const isAuto = auto && !bypass;
  return {
    kind: "merge",
    method,
    auto: isAuto,
    admin: bypass,
    expected_head: prDiffHeadOid || github.head_oid || "",
    delete_branch: deleteBranch && !isAuto,
  };
}

export function effectiveMerge(model: MergeBoxModel, bypass: boolean): MergeBoxModel["merge"] {
  if (model.merge && bypass && model.offerBypass) return { enabled: true, auto: false, reason: null };
  return model.merge;
}

export interface PrTarget {
  owner: string;
  repo: string;
  number: number;
}

export function prTarget(github: GithubStatusSnapshot): PrTarget {
  return { owner: github.owner, repo: github.repo, number: github.number };
}

export function mergeHeadNote(
  github: GithubStatusSnapshot,
  prDiffHeadOid: string | null | undefined,
): { text: string; warn: boolean; blocksMerge: boolean } | null {
  const head = github.head_oid;
  if (!head) return null;
  const short = head.slice(0, 7);
  if (!prDiffHeadOid) {
    return {
      text: `This view shows your local branch. The merge lands PR head ${short}.`,
      warn: false,
      blocksMerge: false,
    };
  }
  if (prDiffHeadOid !== head) {
    return {
      text: `The PR head on GitHub (${short}) is not the diff on screen (${prDiffHeadOid.slice(0, 7)}). Sync the diff, or wait for the status to refresh.`,
      warn: true,
      blocksMerge: true,
    };
  }
  return null;
}

export function confirmLabel(action: PrActionRequest, github: GithubStatusSnapshot): string {
  switch (action.kind) {
    case "merge":
      if (action.admin) {
        return `Bypass rules and ${methodLabel(action.method).toLowerCase()} #${github.number} into ${github.base_ref}?`;
      }
      if (github.base_has_merge_queue) return `Add #${github.number} to the ${github.base_ref} merge queue?`;
      return action.auto
        ? `Enable auto-merge (${action.method}) for #${github.number}?`
        : `${methodLabel(action.method)} #${github.number} into ${github.base_ref}?`;
    case "close":
      return `Close #${github.number} without merging?`;
    case "delete_branch":
      return `Delete ${github.head_ref} on GitHub?`;
    default:
      return "Confirm?";
  }
}

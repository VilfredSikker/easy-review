// ADR 0178
import { tick } from "svelte";
import type { PrInfo } from "$lib/pageTypes";

export interface PrOpenHint {
  baseRef: string;
  headRef: string;
  headOid: string;
  updatedAt: string;
  title: string;
  author: string;
}

export type PrOpenChoice = "ask" | "new-tab" | "replace";

const ALWAYS_OPEN_HERE_KEY = "er.alwaysOpenHere";

type PrefStorage = Pick<Storage, "getItem" | "setItem" | "removeItem">;

function defaultStorage(): PrefStorage | null {
  try {
    return typeof localStorage === "undefined" ? null : localStorage;
  } catch {
    return null;
  }
}

export function loadAlwaysOpenHere(storage: PrefStorage | null = defaultStorage()): boolean {
  try {
    return storage?.getItem(ALWAYS_OPEN_HERE_KEY) === "1";
  } catch {
    return false;
  }
}

function writeBestEffort(write: () => void): boolean {
  try {
    write();
    return true;
  } catch {
    return false;
  }
}

export function saveAlwaysOpenHere(on: boolean, storage: PrefStorage | null = defaultStorage()): void {
  writeBestEffort(() => {
    if (on) storage?.setItem(ALWAYS_OPEN_HERE_KEY, "1");
    else storage?.removeItem(ALWAYS_OPEN_HERE_KEY);
  });
}

function wantsNewTab(e: Pick<MouseEvent, "metaKey" | "ctrlKey"> & { button?: number }): boolean {
  return e.metaKey || e.ctrlKey || e.button === 1;
}

export function resolvePrOpen(
  e: (Pick<MouseEvent, "metaKey" | "ctrlKey"> & { button?: number }) | null,
  alwaysOpenHere: boolean = loadAlwaysOpenHere(),
): PrOpenChoice {
  if (e && wantsNewTab(e)) return "new-tab";
  return alwaysOpenHere ? "replace" : "ask";
}

export function shouldReplaceTab(e: MouseEvent): boolean {
  return !wantsNewTab(e);
}

export interface KeyTarget {
  tagName: string;
  hasAttribute(name: string): boolean;
}

export function tabOpenKeyChoice(
  e: Pick<KeyboardEvent, "key" | "metaKey" | "ctrlKey">,
  target: KeyTarget | null,
): "new-tab" | "replace" | null {
  if (e.key !== "Enter") return null;
  if (target?.tagName === "INPUT") return null;
  if (e.metaKey || e.ctrlKey) return "replace";
  if (target?.tagName === "BUTTON" && !target.hasAttribute("data-tm-primary")) return null;
  return "new-tab";
}

export interface TabOpenRequest {
  key: string;
  title: string;
  ref: string;
  context: string;
  iconPath: string;
  tone: string;
  quote: string | null;
}

function nextAnimationFrame(): Promise<void> {
  return new Promise((resolve) => {
    if (typeof requestAnimationFrame === "function") {
      requestAnimationFrame(() => resolve());
    } else {
      setTimeout(resolve, 0);
    }
  });
}

export async function yieldForPendingPaint() {
  await tick();
  await nextAnimationFrame();
}

export function remoteParts(project: { remote?: string | null }): { owner: string; repo: string } | null {
  const remote = project.remote?.trim();
  if (!remote) return null;
  const withoutScheme = remote
    .replace(/^https?:\/\/github\.com\//, "")
    .replace(/\.git$/, "")
    .replace(/^\/+|\/+$/g, "");
  const [owner, repo] = withoutScheme.split("/");
  if (!owner || !repo) return null;
  return { owner, repo };
}

export function buildPrHint(pr: PrInfo): PrOpenHint | undefined {
  if (!pr.base_ref?.trim() || !pr.head_ref?.trim() || !pr.head_oid?.trim()) {
    return undefined;
  }
  return {
    baseRef: pr.base_ref,
    headRef: pr.head_ref,
    headOid: pr.head_oid,
    updatedAt: pr.updated_at,
    title: pr.title,
    author: pr.author,
  };
}

const PR_HOVER_PREFETCH_DELAY_MS = 150;

type InvokeFn = (cmd: string, args: Record<string, unknown>) => Promise<unknown>;

let prefetchSend: InvokeFn = () => Promise.resolve();

export function routePrefetches(send: InvokeFn): void {
  prefetchSend = send;
}

export function sendPrefetch(command: string, args: Record<string, unknown>): Promise<unknown> {
  return prefetchSend(command, args);
}

export function createPrPrefetch(
  invokeFn: InvokeFn = (command, args) => prefetchSend(command, args),
  delayMs = PR_HOVER_PREFETCH_DELAY_MS,
) {
  const prPrefetchTimers = new Map<string, ReturnType<typeof setTimeout>>();

  function schedulePrPrefetch(projectId: string, pr: PrInfo) {
    if (!pr.head_oid || !pr.base_ref) return;
    const key = `${projectId}:${pr.number}`;
    if (prPrefetchTimers.has(key)) return;
    const timer = setTimeout(() => {
      prPrefetchTimers.delete(key);
      invokeFn("prefetch_pr_open", {
        projectId,
        prNumber: pr.number,
        hint: buildPrHint(pr),
      }).catch(() => {});
    }, delayMs);
    prPrefetchTimers.set(key, timer);
  }

  function scheduleRemotePrPrefetch(project: { id: string; remote?: string | null }, pr: PrInfo) {
    const parts = remoteParts(project);
    if (!parts) return;
    const key = `remote:${project.id}:${pr.number}`;
    if (prPrefetchTimers.has(key)) return;
    const timer = setTimeout(() => {
      prPrefetchTimers.delete(key);
      invokeFn("prefetch_remote_pr_open", {
        owner: parts.owner,
        repo: parts.repo,
        number: pr.number,
      }).catch(() => {});
    }, delayMs);
    prPrefetchTimers.set(key, timer);
  }

  function cancelPrPrefetch(projectId: string, prNumber: number) {
    for (const key of [`${projectId}:${prNumber}`, `remote:${projectId}:${prNumber}`]) {
      const timer = prPrefetchTimers.get(key);
      if (timer !== undefined) {
        clearTimeout(timer);
        prPrefetchTimers.delete(key);
      }
    }
  }

  return { schedulePrPrefetch, scheduleRemotePrPrefetch, cancelPrPrefetch };
}

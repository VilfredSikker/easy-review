const STORAGE_KEY = "erGithubCallLog";

export type Invoke = <T>(command: string, args?: Record<string, unknown>) => Promise<T>;

export interface GithubUsageDeps {
  invoke: Invoke;
  storage: Pick<Storage, "getItem" | "setItem"> | undefined;
}

async function tauriInvoke<T>(command: string, args?: Record<string, unknown>): Promise<T> {
  const { invoke } = await import("@tauri-apps/api/core");
  return invoke<T>(command, args);
}

function browserDeps(): GithubUsageDeps {
  let storage: Storage | undefined;
  try {
    storage = globalThis.localStorage;
  } catch {
    storage = undefined;
  }
  return { invoke: tauriInvoke, storage };
}

export function githubCallLogOn(deps: GithubUsageDeps = browserDeps()): boolean {
  try {
    return deps.storage?.getItem(STORAGE_KEY) === "1";
  } catch {
    return false;
  }
}

export async function applyGithubCallLog(deps: GithubUsageDeps = browserDeps()): Promise<void> {
  if (githubCallLogOn(deps)) await deps.invoke("set_github_call_log", { on: true });
}

export async function toggleGithubCallLog(deps: GithubUsageDeps = browserDeps()): Promise<boolean> {
  const on = !githubCallLogOn(deps);
  deps.storage?.setItem(STORAGE_KEY, on ? "1" : "0");
  await deps.invoke("set_github_call_log", { on });
  return on;
}

export function githubUsageReport(deps: GithubUsageDeps = browserDeps()): Promise<string> {
  return deps.invoke<string>("github_usage_report");
}

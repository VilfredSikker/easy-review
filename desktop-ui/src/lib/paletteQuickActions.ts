import { invoke } from "@tauri-apps/api/core";
import { copyToClipboard } from "$lib/clipboard";
import { openExternalUrl } from "$lib/openExternalUrl";
import { buildPrHint, remoteParts } from "$lib/prOpen";
import { asErError } from "$lib/protocol/client";
import { app } from "$lib/stores/app.svelte";
import type { PrInfo, ProjectView } from "$lib/pageTypes";

async function copyWithToast(text: string, message: string): Promise<void> {
  try {
    await copyToClipboard(text);
    app.showToast("success", message);
  } catch (e) {
    app.showToast("error", `Copy failed: ${e}`);
  }
}

export function copyBranchName(branch: string): Promise<void> {
  return copyWithToast(branch, "Branch name copied");
}

export function copyWorktreePath(path: string): Promise<void> {
  return copyWithToast(path, "Worktree path copied");
}

export async function revealWorktree(path: string): Promise<void> {
  try {
    await invoke("reveal_path", { path });
    app.showToast("success", "Revealed in Finder");
  } catch (e) {
    app.showToast("error", `Reveal failed: ${asErError(e).message}`);
  }
}

export function copyPrLink(url: string): Promise<void> {
  return copyWithToast(url, "Copied PR link");
}

export function openPrLink(url: string): Promise<void> {
  return openExternalUrl(url);
}

export async function openListedPr(project: ProjectView, pr: PrInfo): Promise<void> {
  if (project.remote_only) {
    const parts = remoteParts(project);
    if (!parts) return;
    await app.cmd("open_remote_pr", { ...parts, number: pr.number, replace: false });
    return;
  }
  await app.cmd("open_pr_review", {
    projectId: project.id,
    prNumber: pr.number,
    replace: false,
    hint: buildPrHint(pr),
  });
}

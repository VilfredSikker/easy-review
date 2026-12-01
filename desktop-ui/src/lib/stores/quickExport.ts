import { invoke } from "@tauri-apps/api/core";
import { copyToClipboard } from "$lib/clipboard";
import { app } from "./app.svelte";

export type QuickExportOpts = Record<string, unknown>;

const EXPORT_PAGE_DEFAULTS: QuickExportOpts = { includeChecklist: true };

export async function copyReviewExport(opts: QuickExportOpts = EXPORT_PAGE_DEFAULTS): Promise<void> {
  try {
    const body = await invoke<string>("export_review", { opts });
    if (!body.trim()) {
      app.showToast("info", "Nothing to export yet");
      return;
    }
    await copyToClipboard(body);
    const lines = body.split("\n").length;
    app.showToast("success", `Export copied · ${lines} lines of markdown`);
  } catch (e) {
    app.pushLog("error", "export_review", String(e));
    app.showToast("error", `Export failed: ${e}`);
  }
}

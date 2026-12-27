import { check } from "@tauri-apps/plugin-updater";
import { relaunch } from "@tauri-apps/plugin-process";

export type UpdatePhase =
  | { kind: "idle" }
  | { kind: "checking" }
  | { kind: "downloading"; percent: number | null }
  | { kind: "installing" }
  | { kind: "failed"; message: string };

export interface UpdaterDeps {
  check: () => Promise<{
    downloadAndInstall: (
      onEvent: (
        e:
          | { event: "Started"; data: { contentLength?: number } }
          | { event: "Progress"; data: { chunkLength: number } }
          | { event: "Finished" },
      ) => void,
    ) => Promise<void>;
  } | null>;
  relaunch: () => Promise<void>;
}

const tauriDeps: UpdaterDeps = { check, relaunch };

export async function installAppUpdate(
  onPhase: (phase: UpdatePhase) => void,
  deps: UpdaterDeps = tauriDeps,
): Promise<boolean> {
  try {
    onPhase({ kind: "checking" });
    const update = await deps.check();
    if (!update) {
      onPhase({ kind: "idle" });
      return false;
    }
    let total: number | null = null;
    let received = 0;
    onPhase({ kind: "downloading", percent: null });
    await update.downloadAndInstall((e) => {
      if (e.event === "Started") {
        total = e.data.contentLength ?? null;
      } else if (e.event === "Progress") {
        received += e.data.chunkLength;
        onPhase({
          kind: "downloading",
          percent: total ? Math.min(100, Math.round((received / total) * 100)) : null,
        });
      } else {
        onPhase({ kind: "installing" });
      }
    });
    await deps.relaunch();
    return true;
  } catch (err) {
    onPhase({ kind: "failed", message: err instanceof Error ? err.message : String(err) });
    return true;
  }
}

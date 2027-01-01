import { asErError } from "$lib/protocol/client";
import type { ToastMessage } from "$lib/stores/app.svelte";
import { openSource, type SourceAt } from "$lib/tabCommands";

export type SourceToast = (
  kind: ToastMessage["kind"],
  message: string,
  durationMs?: number,
  opts?: { persist?: boolean; action?: ToastMessage["action"] },
) => void;

export async function openInVsCodeAt(at: SourceAt, toast: SourceToast): Promise<void> {
  try {
    const res = await openSource("open_in_vscode", at);
    if (res.kind === "needs_checkout") toast("info", res.target);
  } catch (err) {
    toast("error", `VS Code: ${asErError(err).message}`);
  }
}

// ADR 0197
export async function openSourceAt(at: SourceAt, toast: SourceToast): Promise<void> {
  try {
    const res = await openSource("open_source", at);
    if (res.kind === "needs_checkout") {
      toast("info", "Create editable worktree to open locally");
    } else if (res.kind === "terminal_editor") {
      toast("warn", `$EDITOR ${res.target} runs in a terminal, so it cannot open here`, undefined, {
        persist: true,
        action: { label: "Open in VS Code", onClick: () => void openInVsCodeAt(at, toast) },
      });
    }
  } catch (err) {
    toast("error", `Open source: ${asErError(err).message}`);
  }
}

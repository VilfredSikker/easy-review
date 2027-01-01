import { beforeEach, describe, expect, it, mock } from "bun:test";
import type { OpenSource } from "$lib/protocol/generated/OpenSource";

const calls: [string, Record<string, unknown>][] = [];
const answers: Record<string, OpenSource | Error> = {};
const tauriCore = await import("@tauri-apps/api/core");
mock.module("@tauri-apps/api/core", () => ({
  ...tauriCore,
  invoke: (command: string, args: Record<string, unknown>) => {
    calls.push([command, args]);
    const answer = answers[command];
    return answer instanceof Error ? Promise.reject(answer) : Promise.resolve(answer);
  },
}));

const { openSourceAt } = await import("./sourceOpen");
const { nameShownTab } = await import("./tabCommands");

type Shown = { kind: string; message: string; opts?: { persist?: boolean; action?: { label: string; onClick: () => void } } };

function recorder() {
  const shown: Shown[] = [];
  const toast = (kind: string, message: string, _ms?: number, opts?: Shown["opts"]) => {
    shown.push({ kind, message, opts });
  };
  return { shown, toast };
}

describe("opening the selected file in the person's editor", () => {
  beforeEach(() => {
    calls.length = 0;
    for (const key of Object.keys(answers)) delete answers[key];
    nameShownTab(() => 4);
  });

  it("offers VS Code at the same file and line when $EDITOR runs in a terminal", async () => {
    answers.open_source = { kind: "terminal_editor", target: "vim" };
    answers.open_in_vscode = { kind: "opened_local", target: "/repo/src/ledger.rs" };
    const { shown, toast } = recorder();

    await openSourceAt({ path: "src/ledger.rs", line: 12 }, toast);

    expect(shown).toHaveLength(1);
    expect(shown[0].kind).toBe("warn");
    expect(shown[0].message).toContain("vim");
    expect(shown[0].opts?.persist).toBe(true);
    expect(shown[0].opts?.action?.label).toBe("Open in VS Code");

    shown[0].opts?.action?.onClick();
    await Promise.resolve();
    expect(calls).toEqual([
      ["open_source", { tab: 4, path: "src/ledger.rs", line: 12 }],
      ["open_in_vscode", { tab: 4, path: "src/ledger.rs", line: 12 }],
    ]);
    expect(shown).toHaveLength(1);
  });

  it("says nothing when the editor opened, and names a missing checkout or a failure", async () => {
    const { shown, toast } = recorder();
    answers.open_source = { kind: "opened_local", target: "/repo/a.rs" };
    await openSourceAt({ path: "a.rs", line: 1 }, toast);
    expect(shown).toEqual([]);

    answers.open_source = { kind: "needs_checkout", target: "No local checkout" };
    await openSourceAt({ path: "a.rs", line: 1 }, toast);
    answers.open_source = new Error("spawn failed");
    await openSourceAt({ path: "a.rs", line: 1 }, toast);
    expect(shown.map((s) => s.kind)).toEqual(["info", "error"]);
    expect(shown[1].message).toBe("Open source: spawn failed");
  });
});

import { beforeEach, describe, expect, it, mock } from "bun:test";

const calls: [string, Record<string, unknown> | undefined][] = [];
const tauriCore = await import("@tauri-apps/api/core");
mock.module("@tauri-apps/api/core", () => ({
  ...tauriCore,
  Channel: class {
    onmessage: (value: unknown) => void = () => {};
  },
  invoke: (command: string, args?: Record<string, unknown>) => {
    calls.push([command, args]);
    return Promise.resolve();
  },
}));

const host = await import("./browserHost");

describe("the browser commands", () => {
  beforeEach(() => {
    calls.length = 0;
  });

  it("each names its tab by key", async () => {
    await host.browserEnsure("http://localhost:5173/", 1017);
    await host.browserNavigate("http://localhost:5173/a", 1017);
    await host.browserSetBounds(1, 2, 3, 4, 1017);
    await host.browserSendToPage({ ping: true }, 1017);
    await host.browserSendToPage({ __er_sync_pins: true, items: [] }, 1017, "http://localhost:5173/a");
    await host.browserSetAnnotateMode(true, 1017);
    await host.browserReload(1017);
    await host.browserBack(1017);
    await host.browserForward(1017);
    await host.browserHide(1017);
    expect(calls).toEqual([
      ["browser_ensure", { url: "http://localhost:5173/", tab: 1017 }],
      ["browser_navigate", { url: "http://localhost:5173/a", tab: 1017 }],
      ["browser_set_bounds", { x: 1, y: 2, width: 3, height: 4, tab: 1017 }],
      ["browser_send_to_page", { payload: { ping: true }, tab: 1017 }],
      [
        "browser_send_to_page",
        { payload: { __er_sync_pins: true, items: [] }, tab: 1017, page: "http://localhost:5173/a" },
      ],
      ["browser_set_annotate_mode", { active: true, tab: 1017 }],
      ["browser_reload", { tab: 1017 }],
      ["browser_back", { tab: 1017 }],
      ["browser_forward", { tab: 1017 }],
      ["browser_hide", { tab: 1017 }],
    ]);
  });

  it("pops the native menu with its states", async () => {
    const state = {
      tipsOn: true,
      canClearPage: false,
      canClearAll: false,
      canCopyPage: false,
      canCopyAll: false,
      canCopyLink: true,
      confirmClearPage: false,
      confirmClearAll: false,
    };
    const picked: string[] = [];
    await host.browserMenu(10, 20, state, (action) => picked.push(action));
    expect(calls).toHaveLength(1);
    const [command, args] = calls[0] ?? [];
    expect(command).toBe("browser_menu");
    expect(args).toMatchObject({ x: 10, y: 20, state });
    const channel = args?.onPick as { onmessage: (action: string) => void };
    channel.onmessage("copy_link");
    expect(picked).toEqual(["copy_link"]);
  });

  it("hides every page when no tab is named", async () => {
    await host.browserHide();
    expect(calls).toEqual([["browser_hide", { tab: null }]]);
  });
});

import { afterAll, beforeEach, describe, expect, it, mock } from "bun:test";
import type { DiffListState } from "$lib/diffList/diffListState";
import type { Navigator } from "$lib/nav/navigator";
import type { AppRoute } from "$lib/nav/routes";

const calls: string[] = [];
const log = (name: string) => () => {
  calls.push(name);
};

const state = {
  paletteOpen: false,
  dismissTopModal: false,
  popoverOpen: false,
  searchOpen: false,
  selectionActive: false,
  highlightActive: false,
  terminalOpen: false,
  modalOpen: false,
  focusedField: false,
  arenaOverlayOpen: false,
  route: { to: "diff", tab: 1 } as AppRoute,
  annotateMode: false,
  browserVisible: false,
  hideReviewed: false,
};
let visiblePath: string | null = null;

let menuPick: { onmessage: (action: string) => void } | null = null;
const tauriCore = await import("@tauri-apps/api/core");
mock.module("@tauri-apps/api/core", () => ({
  ...tauriCore,
  Channel: class {
    onmessage: (action: string) => void = () => {};
  },
  invoke: async (cmd: string, args?: { onPick?: { onmessage: (action: string) => void } }) => {
    if (cmd === "app_shortcuts_listen") menuPick = args?.onPick ?? null;
    calls.push(`invoke:${cmd}`);
    return { kind: "opened", target: "" };
  },
}));
const tauriWindow = await import("@tauri-apps/api/window");
mock.module("@tauri-apps/api/window", () => ({
  ...tauriWindow,
  getCurrentWindow: () => ({ close: log("window.close") }),
}));
const baseSnapshot = {
  active_tab: 1,
  tabs: [{}, {}],
  selected_file: 0,
  files: [
    { path: "a.ts", source_index: 0, reviewed: false, hunks: [] },
    { path: "b.ts", source_index: 1, reviewed: true, hunks: [] },
  ],
};
const collapsedFiles = ["a.ts", "b.ts", "c.ts", "lib/x.ts"].map((path, source_index) => ({
  path,
  source_index,
  reviewed: false,
}));
let snapshot = baseSnapshot;
mock.module("./pageView.svelte", () => ({
  pageView: {
    get current() {
      return snapshot;
    },
    overlay: () => {},
    readTabs: () => {},
  },
}));
mock.module("./tabsResource.svelte", () => ({
  tabsResource: {
    tabs: [
      { idx: 0, is_active: false },
      { idx: 1, is_active: true },
    ],
    active: 1,
    activeKey: null,
  },
}));
mock.module("./app.svelte", () => ({
  app: {
    routeCmds: () => {},
    cmd: (name: string, args?: Record<string, unknown>) => {
      const arg =
        args && "idx" in args ? `:${String(args.idx)}` : args && "path" in args ? `:${String(args.path)}` : "";
      calls.push(`cmd:${name}${arg}`);
      return Promise.resolve();
    },
    togglePanel: (p: string) => calls.push(`togglePanel:${p}`),
    toggleDiffViewMode: log("toggleDiffViewMode"),
    showToast: log("showToast"),
    pushLog: log("pushLog"),
    showEmptyState: false,
    get hideReviewed() {
      return state.hideReviewed;
    },
  },
}));
mock.module("./terminal.svelte", () => ({
  terminal: {
    get open() {
      return state.terminalOpen;
    },
    toggle: log("terminal.toggle"),
  },
}));
mock.module("./browser.svelte", () => ({
  browser: {
    get layout() {
      return state.browserVisible ? "split" : "hidden";
    },
    get annotateMode() {
      return state.annotateMode;
    },
    setAnnotateMode: (v: boolean) => calls.push(`browser.setAnnotateMode:${v}`),
    cycleLayout: log("browser.cycleLayout"),
    setLayout: (l: string) => calls.push(`browser.setLayout:${l}`),
  },
}));
mock.module("$lib/stores/prUrlModal.svelte", () => ({ openPrUrlModal: log("openPrUrlModal") }));
mock.module("./overlay.svelte", () => ({
  overlay: {
    dismissTopModal: () => {
      calls.push("overlay.dismissTopModal");
      return state.dismissTopModal;
    },
  },
}));
mock.module("./commandPalette.svelte", () => ({
  commandPalette: {
    get open() {
      return state.paletteOpen;
    },
  },
}));
const collapsed = new Set<string>();
mock.module("$lib/stores/fileTreeCollapse.svelte", () => ({
  fileTreeCollapse: { collapsed },
}));
let drawnPaths = ["a.ts"];
const list = {
  selection: {
    get hasSelection() {
      return state.selectionActive;
    },
    clear: log("diffSel.clear"),
  },
  highlight: {
    get popoverOpen() {
      return state.popoverOpen;
    },
    get searchOpen() {
      return state.searchOpen;
    },
    get active() {
      return state.highlightActive;
    },
    closePopover: log("refHighlight.closePopover"),
    closeSearch: log("refHighlight.closeSearch"),
    clear: log("refHighlight.clear"),
    openSearch: (prefill: string | null) => calls.push(`refHighlight.openSearch:${prefill}`),
  },
  nav: {
    scrollToFile: async (p: string) => {
      calls.push(`diffNav.scrollToFile:${p}`);
    },
    drawnFilePaths: () => drawnPaths,
    visibleFilePath: () => visiblePath,
  },
} as unknown as DiffListState;
mock.module("$lib/stores/rightRail.svelte", () => ({ rightRail: { toggle: log("rightRail.toggle") } }));
const nav = {
  get current() {
    return state.route;
  },
  go: async (route: { to: string }) => {
    calls.push(`nav.go:${route.to}`);
  },
  leave: async () => {
    calls.push("nav.leave");
  },
  pageAvailable: () => true,
  activeTab: () => ({ key: 1 }),
} as unknown as Navigator;
mock.module("./quickExport", () => ({ copyReviewExport: log("copyReviewExport") }));
mock.module("./arena.svelte", () => ({
  arena: {
    get overlayOpen() {
      return state.arenaOverlayOpen;
    },
  },
}));

let handler: ((e: KeyboardEvent) => void) | null = null;
const fieldEl = {
  tagName: "INPUT",
  isContentEditable: false,
  blur: log("field.blur"),
  closest: () => null,
};

const realGlobals = { window: globalThis.window, document: globalThis.document };
afterAll(() => {
  Object.assign(globalThis, realGlobals);
  mock.restore();
});

Object.assign(globalThis, {
  window: {
    addEventListener: (_type: string, fn: (e: KeyboardEvent) => void) => {
      handler = fn;
    },
    removeEventListener: () => {},
    getSelection: () => null,
  },
  document: {
    hasFocus: () => true,
    get activeElement() {
      return state.focusedField ? fieldEl : null;
    },
    querySelector: (sel: string) => {
      if (sel === "[data-modal]") return state.modalOpen ? {} : null;
      calls.push(`querySelector:${sel}`);
      return null;
    },
  },
});

const { initKeyboard, fileStep, registerRepoEscape } = await import("./keyboard");
initKeyboard({ nav, activeDiff: () => list });

interface KeyInit {
  key: string;
  code?: string;
  metaKey?: boolean;
  ctrlKey?: boolean;
  shiftKey?: boolean;
  altKey?: boolean;
  inField?: boolean;
  inTerminal?: boolean;
}

function press(init: KeyInit): { calls: string[]; prevented: boolean } {
  calls.length = 0;
  let prevented = false;
  const target = {
    tagName: init.inField ? "INPUT" : "DIV",
    isContentEditable: false,
    closest: (sel: string) => (sel === ".xterm" && init.inTerminal ? {} : null),
  };
  const e = {
    key: init.key,
    code: init.code ?? "",
    metaKey: init.metaKey ?? false,
    ctrlKey: init.ctrlKey ?? false,
    shiftKey: init.shiftKey ?? false,
    altKey: init.altKey ?? false,
    target,
    preventDefault: () => {
      prevented = true;
    },
    stopPropagation: log("stopPropagation"),
  } as unknown as KeyboardEvent;
  if (!handler) throw new Error("initKeyboard did not register a listener");
  handler(e);
  return { calls: [...calls], prevented };
}

beforeEach(() => {
  for (const k of Object.keys(state) as (keyof typeof state)[]) if (k !== "route") Object.assign(state, { [k]: false });
  state.route = { to: "diff", tab: 1 };
  visiblePath = null;
  collapsed.clear();
  drawnPaths = ["a.ts"];
  snapshot = baseSnapshot;
});

describe("Escape precedence", () => {
  it("leaves Escape to an open command palette", () => {
    state.paletteOpen = true;
    expect(press({ key: "Escape" })).toEqual({ calls: [], prevented: false });
  });

  it("dismisses the top modal first", () => {
    state.dismissTopModal = true;
    state.popoverOpen = true;
    expect(press({ key: "Escape" })).toEqual({ calls: ["overlay.dismissTopModal"], prevented: true });
  });

  it("then the usages popover, search bar, diff selection, identifier highlight", () => {
    state.popoverOpen = state.searchOpen = state.selectionActive = state.highlightActive = true;
    expect(press({ key: "Escape" }).calls).toEqual(["overlay.dismissTopModal", "refHighlight.closePopover"]);
    state.popoverOpen = false;
    expect(press({ key: "Escape" }).calls).toEqual(["overlay.dismissTopModal", "refHighlight.closeSearch"]);
    state.searchOpen = false;
    expect(press({ key: "Escape" }).calls).toEqual(["overlay.dismissTopModal", "diffSel.clear"]);
    state.selectionActive = false;
    expect(press({ key: "Escape" })).toEqual({
      calls: ["overlay.dismissTopModal", "refHighlight.clear"],
      prevented: true,
    });
  });

  it("still blurs a field when annotation mode is on but the browser is hidden", () => {
    state.annotateMode = true;
    state.focusedField = true;
    expect(press({ key: "Escape" })).toEqual({
      calls: ["overlay.dismissTopModal", "field.blur"],
      prevented: true,
    });
  });

  it("ends annotation mode before blurring a field, after the modals and overlays", () => {
    state.browserVisible = true;
    state.annotateMode = true;
    state.focusedField = true;
    expect(press({ key: "Escape" })).toEqual({
      calls: ["overlay.dismissTopModal", "browser.setAnnotateMode:false"],
      prevented: true,
    });
    state.dismissTopModal = true;
    expect(press({ key: "Escape" })).toEqual({ calls: ["overlay.dismissTopModal"], prevented: true });
    state.dismissTopModal = false;
    state.paletteOpen = true;
    expect(press({ key: "Escape" })).toEqual({ calls: [], prevented: false });
  });

  it("leaves Escape alone for annotation mode when it is off", () => {
    expect(press({ key: "Escape" }).calls).not.toContain("browser.setAnnotateMode:false");
  });

  it("then blurs a focused field", () => {
    state.focusedField = true;
    expect(press({ key: "Escape" })).toEqual({
      calls: ["overlay.dismissTopModal", "field.blur"],
      prevented: true,
    });
  });

  it("falls through without preventDefault when nothing is dismissed", () => {
    expect(press({ key: "Escape" })).toEqual({ calls: ["overlay.dismissTopModal"], prevented: false });
  });
});

describe("Repo Home", () => {
  it("leaves it on Escape, opens the active tab's page on 1, 2 and 3, and keeps the diff keys off it", () => {
    state.route = { to: "repo", project: "ledger", page: "overview" };
    expect(press({ key: "Escape" })).toEqual({ calls: ["overlay.dismissTopModal", "nav.leave"], prevented: true });
    expect(press({ key: "1" })).toEqual({ calls: ["nav.go:overview"], prevented: true });
    expect(press({ key: "3" })).toEqual({ calls: ["nav.go:diff"], prevented: true });
    expect(press({ key: "j" })).toEqual({ calls: [], prevented: false });
  });

  it("lets the page close what it has open before Escape leaves", () => {
    state.route = { to: "repo", project: "ledger", page: "architecture" };
    let open = true;
    registerRepoEscape(() => {
      const closed = open;
      open = false;
      return closed;
    });
    expect(press({ key: "Escape" })).toEqual({ calls: ["overlay.dismissTopModal"], prevented: true });
    expect(press({ key: "Escape" })).toEqual({ calls: ["overlay.dismissTopModal", "nav.leave"], prevented: true });
    registerRepoEscape(null);
  });
});

describe("modifier shortcuts", () => {
  it("Ctrl+Q closes the window without preventDefault", () => {
    expect(press({ key: "q", ctrlKey: true })).toEqual({ calls: ["window.close"], prevented: false });
  });

  it("Cmd+K is left to the palette", () => {
    expect(press({ key: "k", metaKey: true })).toEqual({ calls: [], prevented: false });
  });

  it("Cmd+F opens search even from a field", () => {
    expect(press({ key: "f", metaKey: true, inField: true })).toEqual({
      calls: ["stopPropagation", "refHighlight.openSearch:null"],
      prevented: true,
    });
  });

  it("leaves Cmd+B, Cmd+Shift+B and Cmd+Shift+E to the app menu, unhandled, so they act once", () => {
    for (const init of [
      { key: "b", metaKey: true },
      { key: "B", metaKey: true, shiftKey: true },
      { key: "E", metaKey: true, shiftKey: true },
    ]) {
      expect(press(init)).toEqual({ calls: [], prevented: false });
    }
  });

  it("runs the menu's pick through the same action as the key", () => {
    calls.length = 0;
    menuPick?.onmessage("browser-cycle");
    menuPick?.onmessage("export-review");
    menuPick?.onmessage("delete-everything");
    expect(calls).toEqual(["browser.cycleLayout", "nav.go:export"]);
  });

  it("does nothing on the menu's Cmd+B while a field, the terminal or a contenteditable has focus", () => {
    state.focusedField = true;
    for (const field of [
      { tagName: "INPUT", isContentEditable: false },
      { tagName: "TEXTAREA", isContentEditable: false },
      { tagName: "DIV", isContentEditable: true },
    ]) {
      Object.assign(fieldEl, field);
      calls.length = 0;
      menuPick?.onmessage("browser-cycle");
      menuPick?.onmessage("browser-fullscreen");
      expect(calls, field.tagName).toEqual([]);
    }
    Object.assign(fieldEl, { tagName: "INPUT", isContentEditable: false });
  });

  it("Ctrl+B cycles the browser, but not from a field unless a modal is open", () => {
    expect(press({ key: "b", ctrlKey: true }).calls).toEqual(["browser.cycleLayout"]);
    expect(press({ key: "b", ctrlKey: true, inField: true }).calls).toEqual([]);
    state.modalOpen = true;
    expect(press({ key: "b", ctrlKey: true, inField: true }).calls).toEqual(["browser.cycleLayout"]);
  });

  it("Ctrl+Shift+B toggles fullscreen browser", () => {
    expect(press({ key: "B", ctrlKey: true, shiftKey: true }).calls).toEqual(["browser.setLayout:fullscreen"]);
  });

  it("Ctrl+Shift+E opens the export view", () => {
    expect(press({ key: "e", ctrlKey: true, shiftKey: true }).calls).toEqual(["nav.go:export"]);
  });

  it("Cmd+Shift+C copies the export, from a field too", () => {
    expect(press({ key: "C", metaKey: true, shiftKey: true })).toEqual({
      calls: ["copyReviewExport"],
      prevented: true,
    });
    expect(press({ key: "c", ctrlKey: true, shiftKey: true, inField: true }).calls).toEqual(["copyReviewExport"]);
  });

  it("Cmd+C without Shift is left to the platform copy", () => {
    expect(press({ key: "c", metaKey: true })).toEqual({ calls: [], prevented: false });
  });

  it("Cmd+O opens a worktree, Cmd+Shift+O the PR URL modal", () => {
    expect(press({ key: "o", metaKey: true }).calls).toEqual(["cmd:open_worktree"]);
    expect(press({ key: "O", metaKey: true, shiftKey: true }).calls).toEqual(["openPrUrlModal"]);
  });

  it("Cmd+P focuses the sidebar search, falling back to the file filter", () => {
    expect(press({ key: "p", metaKey: true }).calls).toEqual([
      "querySelector:[data-left-sidebar-search-input]",
      'querySelector:input[placeholder^="Filter files"]',
    ]);
  });

  it("Cmd+T toggles the terminal; from a field only while it is open", () => {
    expect(press({ key: "t", metaKey: true }).calls).toEqual(["terminal.toggle"]);
    expect(press({ key: "t", metaKey: true, inField: true }).calls).toEqual([]);
    state.terminalOpen = true;
    expect(press({ key: "t", metaKey: true, inField: true }).calls).toEqual(["terminal.toggle"]);
  });

  it("inside the terminal only Cmd+T gets through", () => {
    expect(press({ key: "j", inTerminal: true }).calls).toEqual([]);
    expect(press({ key: "t", metaKey: true, inTerminal: true }).calls).toEqual(["terminal.toggle"]);
  });

  it("Cmd+Shift+T opens a tab", () => {
    expect(press({ key: "t", metaKey: true, shiftKey: true }).calls).toEqual(["cmd:new_tab"]);
  });

  it("Cmd+W, Cmd+Shift+W, Ctrl+Tab and Ctrl+Shift+Tab are left to the native menu everywhere", () => {
    const owned = [
      { key: "w", metaKey: true },
      { key: "W", metaKey: true, shiftKey: true },
      { key: "Tab", ctrlKey: true },
      { key: "Tab", ctrlKey: true, shiftKey: true },
    ];
    for (const init of owned) {
      for (const where of [{}, { inField: true }, { inTerminal: true }]) {
        expect(press({ ...init, ...where })).toEqual({ calls: [], prevented: false });
      }
    }
  });

  it("Cmd+W closes no tab from the page, so the menu's close is the only one", () => {
    expect(press({ key: "w", metaKey: true }).calls).toEqual([]);
    state.modalOpen = true;
    expect(press({ key: "w", metaKey: true }).calls).toEqual([]);
  });

  it("Ctrl+W stays the page's and the terminal's", () => {
    expect(press({ key: "w", ctrlKey: true, inTerminal: true })).toEqual({ calls: [], prevented: false });
  });

  it("Cmd+digit selects a tab, and swallows an out-of-range digit without preventDefault", () => {
    expect(press({ key: "2", metaKey: true })).toEqual({ calls: ["cmd:select_tab:1"], prevented: true });
    expect(press({ key: "9", metaKey: true })).toEqual({ calls: [], prevented: false });
  });

  it("Cmd+R force-refreshes the diff", () => {
    expect(press({ key: "r", metaKey: true }).calls).toEqual(["cmd:force_refresh_diff"]);
  });
});

describe("panel toggles", () => {
  it("[ ] \\ toggle panels without modifiers", () => {
    expect(press({ key: "[" }).calls).toEqual(["togglePanel:left"]);
    expect(press({ key: "]" }).calls).toEqual(["rightRail.toggle"]);
    expect(press({ key: "\\" }).calls).toEqual(["togglePanel:tree"]);
  });

  it("] and [ toggle the panels in the Tour too, never stepping pillars", () => {
    state.route = { to: "tour", tab: 1 };
    expect(press({ key: "]" })).toEqual({ calls: ["rightRail.toggle"], prevented: true });
    expect(press({ key: "]", metaKey: true }).calls).toEqual(["rightRail.toggle"]);
    expect(press({ key: "[" }).calls).toEqual(["togglePanel:left"]);
  });

  it("are blocked by a modal unless Cmd is held", () => {
    state.modalOpen = true;
    expect(press({ key: "[" }).calls).toEqual([]);
    expect(press({ key: "[", metaKey: true }).calls).toEqual(["togglePanel:left"]);
  });
});

describe("bare keys", () => {
  it("backtick toggles the terminal", () => {
    expect(press({ key: "`" })).toEqual({ calls: ["terminal.toggle"], prevented: true });
  });

  it("j/k move through files in tree order", async () => {
    expect(press({ key: "j" }).calls).toEqual(["cmd:select_file:1"]);
    await Promise.resolve();
    expect(calls).toEqual(["cmd:select_file:1", "diffNav.scrollToFile:b.ts"]);
    expect(press({ key: "k" }).calls).toEqual(["cmd:select_file:1"]);
  });

  it("j/k skip files that Hide reviewed took out of the diff", () => {
    snapshot = {
      ...baseSnapshot,
      files: [...baseSnapshot.files, { path: "c.ts", source_index: 2, reviewed: false, hunks: [] }],
    };
    expect(press({ key: "j" }).calls).toEqual(["cmd:select_file:1"]);
    state.hideReviewed = true;
    expect(press({ key: "j" }).calls).toEqual(["cmd:select_file:2"]);
  });

  it("j/k step from a reviewed file that Hide reviewed took out to its drawn neighbours", () => {
    snapshot = {
      ...baseSnapshot,
      selected_file: 1,
      files: [...baseSnapshot.files, { path: "c.ts", source_index: 2, reviewed: false, hunks: [] }],
    };
    state.hideReviewed = true;
    expect(press({ key: "j" }).calls).toEqual(["cmd:select_file:2"]);
    expect(press({ key: "k" }).calls).toEqual(["cmd:select_file:0"]);
  });

  it("j/k follow the drawn pillar order in the Tour", () => {
    state.route = { to: "tour", tab: 1 };
    expect(press({ key: "j" }).calls).toEqual(["cmd:select_file:0"]);
  });

  it("r toggles reviewed on the file being read, else the selected one", () => {
    expect(press({ key: "r" })).toEqual({ calls: ["cmd:mark_reviewed:a.ts"], prevented: true });
    visiblePath = "b.ts";
    expect(press({ key: "r" }).calls).toEqual(["cmd:unmark_reviewed:b.ts"]);
  });

  it("d, R, / and e reach their actions", () => {
    expect(press({ key: "d" })).toEqual({ calls: ["toggleDiffViewMode"], prevented: true });
    expect(press({ key: "R" }).calls).toEqual(["cmd:refresh_diff"]);
    expect(press({ key: "/" }).calls).toEqual(['querySelector:input[placeholder^="Filter files"]']);
    expect(press({ key: "e" }).calls).toEqual(["invoke:open_in_vscode"]);
  });

  it("1, 2 and 3 pick Overview, Tour and Diff", () => {
    state.route = { to: "log", tab: 1 };
    expect(press({ key: "1" })).toEqual({ calls: ["nav.go:overview"], prevented: true });
    expect(press({ key: "2" })).toEqual({ calls: ["nav.go:tour"], prevented: true });
    expect(press({ key: "3" })).toEqual({ calls: ["nav.go:diff"], prevented: true });
    expect(press({ key: "4" })).toEqual({ calls: [], prevented: false });
  });

  it("leave digits to fields and modals, and Cmd+digit to tab selection", () => {
    expect(press({ key: "1", inField: true }).calls).toEqual([]);
    expect(press({ key: "1", metaKey: true }).calls).toEqual(["cmd:select_tab:0"]);
    state.modalOpen = true;
    expect(press({ key: "2" }).calls).toEqual([]);
  });

  it("leave j/k and page digits to the arena overlay while it is open", () => {
    state.arenaOverlayOpen = true;
    expect(press({ key: "j" })).toEqual({ calls: [], prevented: false });
    expect(press({ key: "k" })).toEqual({ calls: [], prevented: false });
    expect(press({ key: "1" })).toEqual({ calls: [], prevented: false });
  });

  it("are ignored in a field, under a modal, or with a modifier", () => {
    expect(press({ key: "d", inField: true }).calls).toEqual([]);
    state.modalOpen = true;
    expect(press({ key: "d" }).calls).toEqual([]);
    state.modalOpen = false;
    expect(press({ key: "d", altKey: true }).calls).toEqual([]);
  });
});

describe("fileStep", () => {
  const asFiles = collapsedFiles as unknown as Parameters<typeof fileStep>[0]["files"];
  const underCollapsed = { selected_file: 3, files: asFiles };
  const order = ["a.ts", "b.ts", "c.ts"];
  const step = (dir: 1 | -1, o: string[] = order, snap = underCollapsed) => fileStep(snap, o, dir)?.path ?? null;

  it("snaps a selection the order does not hold to the order's first file", () => {
    expect([step(1), step(-1)]).toEqual(["a.ts", "a.ts"]);
  });

  it("steps from a file the drawn list hides to its nearest drawn neighbour, wrapping at the ends", () => {
    const onB = { selected_file: 1, files: asFiles };
    const drawn = ["a.ts", "c.ts"];
    expect([fileStep(onB, order, 1, drawn)?.path, fileStep(onB, order, -1, drawn)?.path]).toEqual(["c.ts", "a.ts"]);
    const onC = { selected_file: 2, files: asFiles };
    expect(fileStep(onC, order, 1, ["a.ts", "b.ts"])?.path).toBe("a.ts");
    const onA = { selected_file: 0, files: asFiles };
    expect(fileStep(onA, order, -1, ["b.ts", "c.ts"])?.path).toBe("c.ts");
  });

  it("skips a Tour path the view lacks", () => {
    const onA = { selected_file: 0, files: asFiles };
    expect(step(1, ["a.ts", "gone.ts"], onA)).toBe("a.ts");
  });
});

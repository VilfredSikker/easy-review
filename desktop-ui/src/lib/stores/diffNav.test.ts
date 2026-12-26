import { plugin } from "bun";
import { afterEach, beforeEach, describe, expect, it, mock } from "bun:test";
import { compileModule } from "svelte/compiler";
import type { DiffNavigator } from "./diffNav.svelte";
import type { CrossFileModel } from "$lib/diffRenderModel";
import type { FileView } from "$lib/pageTypes";

plugin({
  name: "diff-nav-runes",
  setup(build) {
    build.onLoad({ filter: /src\/lib\/stores\/diffNav\.svelte\.ts$/ }, async ({ path }) => {
      const ts = await Bun.file(path).text();
      const js = new Bun.Transpiler({ loader: "ts" }).transformSync(ts);
      return { contents: compileModule(js, { generate: "client", filename: path }).js.code, loader: "js" };
    });
  },
});

const { DiffNavStore } = await import("./diffNav.svelte");

function makeFile(path: string, overrides: Partial<FileView> = {}): FileView {
  return {
    path,
    status: "modified",
    additions: 0,
    deletions: 0,
    reviewed: false,
    compacted: false,
    risk: null,
    finding_count: 0,
    comment_count: 0,
    question_count: 0,
    hunks: [],
    source_index: 0,
    cache_key: "k",
    ...overrides,
  };
}

function makeModel(overrides: Partial<CrossFileModel> = {}): CrossFileModel {
  return {
    identity: "test",
    rows: [],
    cumulativeOffsets: [0],
    totalHeight: 0,
    fileStartRow: new Map(),
    pillarStartRow: new Map(),
    rowFile: new Uint32Array(0),
    threadRowIndex: () => null,
    findingRowIndex: () => null,
    unifiedPairsByFile: new Map(),
    splitRowsByFile: new Map(),
    ...overrides,
  };
}

interface DocStub {
  getElementById: ReturnType<typeof mock>;
}

let origDocument: unknown;
let diffNav = new DiffNavStore();

beforeEach(() => {
  origDocument = (globalThis as { document?: unknown }).document;
  diffNav = new DiffNavStore();
});

afterEach(() => {
  if (origDocument === undefined) {
    delete (globalThis as { document?: unknown }).document;
  } else {
    (globalThis as { document?: unknown }).document = origDocument;
  }
});

function installDocStub(): DocStub {
  const scrollIntoView = mock(() => {});
  const el = {
    scrollIntoView,
    classList: { add: () => {}, remove: () => {} },
    offsetWidth: 0,
  };
  const getElementById = mock(() => el);
  (globalThis as { document: unknown }).document = { getElementById };
  return { getElementById };
}

describe("diffNav store", () => {
  it("keeps the shown list's navigator when a hidden list unregisters its own", () => {
    const list = (path: string): DiffNavigator => ({
      scrollToRow: () => {},
      scrollToEdge: () => {},
      scrollAfterCollapse: async () => {},
      requestFileContent: async () => {},
      getModel: () => null,
      getFiles: () => [makeFile(path)],
      getVisibleFilePath: () => path,
    });
    const tour = list("src/ledger/post.js");
    const diff = list("src/ledger/balance.js");
    diffNav.register(tour);
    diffNav.register(diff);
    diffNav.unregister(tour);
    expect(diffNav.visibleFilePath()).toBe("src/ledger/balance.js");
    diffNav.unregister(diff);
    expect(diffNav.visibleFilePath()).toBeNull();
  });

  it("scrollToFile with no registered navigator is a silent no-op", async () => {
    const doc = installDocStub();
    await expect(diffNav.scrollToFile("a.ts")).resolves.toBeUndefined();
    expect(doc.getElementById).not.toHaveBeenCalled();
  });

  it("legacy mode (getModel() === null) falls back to document.getElementById", async () => {
    const doc = installDocStub();
    const nav: DiffNavigator = {
      scrollToRow: mock(() => {}),
      scrollToEdge: () => {},
      scrollAfterCollapse: async () => {},
      requestFileContent: mock(async () => {}),
      getModel: () => null,
      getFiles: () => [makeFile("foo.ts")],
    };
    diffNav.register(nav);
    await diffNav.scrollToFile("foo.ts");
    expect(doc.getElementById).toHaveBeenCalledTimes(1);
    expect(doc.getElementById.mock.calls[0][0]).toBe("file-foo.ts");
    expect((nav.scrollToRow as ReturnType<typeof mock>)).not.toHaveBeenCalled();
  });

  it("flat mode resolves fileStartRow and calls scrollToRow(idx, 'start')", async () => {
    installDocStub();
    const scrollToRow = mock(() => {});
    const model = makeModel({
      fileStartRow: new Map([["foo.ts", 5]]),
    });
    diffNav.register({
      scrollToRow,
      scrollToEdge: () => {},
      scrollAfterCollapse: async () => {},
      requestFileContent: async () => {},
      getModel: () => model,
      getFiles: () => [makeFile("foo.ts")],
    });
    await diffNav.scrollToFile("foo.ts");
    expect(scrollToRow).toHaveBeenCalledTimes(1);
    expect(scrollToRow.mock.calls[0][0]).toBe(5);
    expect(scrollToRow.mock.calls[0][1]).toBe("start");
  });

  it("scrollToFile triggers requestFileContent for a lazy-stub target", async () => {
    installDocStub();
    const requestFileContent = mock(async () => {});
    const model = makeModel({ fileStartRow: new Map([["lazy.ts", 0]]) });
    diffNav.register({
      scrollToRow: () => {},
      scrollToEdge: () => {},
      scrollAfterCollapse: async () => {},
      requestFileContent,
      getModel: () => model,
      getFiles: () => [makeFile("lazy.ts", { is_lazy_stub: true, source_index: 7 })],
    });
    await diffNav.scrollToFile("lazy.ts");
    expect(requestFileContent).toHaveBeenCalledTimes(1);
    expect(requestFileContent.mock.calls[0][0]).toBe(7);
  });

  it("scrollToThread resolves threadRowIndex and calls scrollToRow(idx, 'center')", async () => {
    installDocStub();
    const scrollToRow = mock(() => {});
    const model = makeModel({
      threadRowIndex: (id) => (id === "t1" ? 12 : null),
    });
    diffNav.register({
      scrollToRow,
      scrollToEdge: () => {},
      scrollAfterCollapse: async () => {},
      requestFileContent: async () => {},
      getModel: () => model,
      getFiles: () => [],
    });
    await diffNav.scrollToThread("t1");
    expect(scrollToRow).toHaveBeenCalledTimes(1);
    expect(scrollToRow.mock.calls[0][0]).toBe(12);
    expect(scrollToRow.mock.calls[0][1]).toBe("center");
  });

  it("scrollToThread falls back to DOM when threadRowIndex returns null", async () => {
    const doc = installDocStub();
    const scrollToRow = mock(() => {});
    const model = makeModel({ threadRowIndex: () => null });
    diffNav.register({
      scrollToRow,
      scrollToEdge: () => {},
      scrollAfterCollapse: async () => {},
      requestFileContent: async () => {},
      getModel: () => model,
      getFiles: () => [],
    });
    await diffNav.scrollToThread("missing");
    expect(scrollToRow).not.toHaveBeenCalled();
    // getElementById called for scroll + flash (same id).
    expect(doc.getElementById).toHaveBeenCalled();
    expect(doc.getElementById.mock.calls[0][0]).toBe("missing");
  });

  it("scrollAfterCollapse delegates to the registered navigator", async () => {
    installDocStub();
    const scrollAfterCollapse = mock(async () => {});
    diffNav.register({
      scrollToRow: () => {},
      scrollToEdge: () => {},
      scrollAfterCollapse,
      requestFileContent: async () => {},
      getModel: () => null,
      getFiles: () => [],
    });
    await diffNav.scrollAfterCollapse("src/a.ts");
    expect(scrollAfterCollapse).toHaveBeenCalledTimes(1);
    expect(scrollAfterCollapse.mock.calls[0][0]).toBe("src/a.ts");
  });

  it("unregister returns the store to the silent no-op state", async () => {
    const doc = installDocStub();
    diffNav.register({
      scrollToRow: () => {},
      scrollToEdge: () => {},
      scrollAfterCollapse: async () => {},
      requestFileContent: async () => {},
      getModel: () => null,
      getFiles: () => [],
    });
    diffNav.unregister();
    await diffNav.scrollToFile("a");
    expect(doc.getElementById).not.toHaveBeenCalled();
  });
});

it("reveals Raw before resolving hunk and finding positions, but preserves file-only mode", async () => {
  installDocStub();
  let raw = false;
  const ensureRaw = mock(() => { raw = true; return true; });
  const scrollToRow = mock(() => {});
  const preview = makeModel({ fileStartRow: new Map([["README.md", 0]]), hunkStartRow: new Map() });
  const source = makeModel({
    fileStartRow: new Map([["README.md", 0]]),
    hunkStartRow: new Map([["README.md", [1]]]),
    cumulativeOffsets: [0,40,62],
    findingRowIndex: () => 2,
  });
  diffNav.register({ ensureRaw, getFindingPath: () => "README.md", scrollToRow,
    scrollToEdge: () => {}, scrollAfterCollapse: async () => {}, requestFileContent: async () => {},
    getFiles: () => [makeFile("README.md")], getModel: () => raw ? source : preview });
  await diffNav.scrollToFile("README.md");
  expect(ensureRaw).not.toHaveBeenCalled();
  await diffNav.scrollToHunk("README.md", 0);
  expect(scrollToRow.mock.calls.at(-1)).toEqual([1,"start"]);
  raw = false;
  await diffNav.scrollToFinding("finding-one");
  expect(scrollToRow.mock.calls.at(-1)).toEqual([2,"center"]);
});

describe("Tour pillars", () => {
  function registerTour(active: string | null) {
    const scrollToRow = mock(() => {});
    const model = makeModel({
      cumulativeOffsets: [0, 120, 160, 280, 320],
      pillarStartRow: new Map([
        ["p1", 0],
        ["p2", 2],
      ]),
    });
    diffNav.register({
      scrollToRow,
      scrollToEdge: () => {},
      scrollAfterCollapse: async () => {},
      requestFileContent: async () => {},
      getModel: () => model,
      getFiles: () => [makeFile("b.ts"), makeFile("a.ts")],
      getActivePillarId: () => active,
      getVisibleFilePath: () => "a.ts",
    } satisfies DiffNavigator);
    return scrollToRow;
  }

  it("scrolls a pillar header to the top", () => {
    const scrollToRow = registerTour(null);
    expect(diffNav.scrollToPillar("p2")).toBe(true);
    expect(scrollToRow).toHaveBeenCalledWith(2, "start");
    expect(diffNav.pendingScrollPx).toBe(160);
    expect(diffNav.scrollToPillar("missing")).toBe(false);
  });

  it("steps to the pillar after the active one", () => {
    const scrollToRow = registerTour("p1");
    expect(diffNav.scrollToNextPillar()).toBe(true);
    expect(scrollToRow).toHaveBeenCalledWith(2, "start");
  });

  it("exposes the drawn order and the file being read", () => {
    registerTour(null);
    expect(diffNav.drawnFilePaths()).toEqual(["b.ts", "a.ts"]);
    expect(diffNav.visibleFilePath()).toBe("a.ts");
  });

  it("does nothing unregistered", () => {
    expect(diffNav.scrollToNextPillar()).toBe(false);
    expect(diffNav.drawnFilePaths()).toEqual([]);
    expect(diffNav.visibleFilePath()).toBeNull();
  });
});

describe("the pending ?file= target", () => {
  it("is taken once, and not again for a value the list already acted on", () => {
    const nav = new DiffNavStore();
    nav.aimAtFile(1, "src/ledger/posting.ts");
    expect(nav.pendingFile).toEqual({ tab: 1, path: "src/ledger/posting.ts" });
    nav.pendingFile = null;
    nav.aimAtFile(1, "src/ledger/posting.ts");
    expect(nav.pendingFile).toBeNull();
    nav.aimAtFile(2, "src/ledger/posting.ts");
    expect(nav.pendingFile?.tab).toBe(2);
  });

  it("is not taken for a value the tree wrote, and a later jump clears it", async () => {
    const nav = new DiffNavStore();
    nav.wroteFile(1, "src/ledger/balance.ts");
    nav.aimAtFile(1, "src/ledger/balance.ts");
    expect(nav.pendingFile).toBeNull();
    nav.aimAtFile(1, "src/ledger/posting.ts");
    await nav.scrollToFile("src/ledger/balance.ts");
    expect(nav.pendingFile).toBeNull();
  });

  it("lets the list let go of a file it was holding when a jump clears the target", async () => {
    const nav = new DiffNavStore();
    const releaseFile = mock(() => {});
    nav.register({
      scrollToRow: () => {},
      scrollToEdge: () => {},
      scrollAfterCollapse: async () => {},
      requestFileContent: async () => {},
      getModel: () => null,
      getFiles: () => [],
      releaseFile,
    });
    nav.aimAtFile(1, "src/ledger/posting.ts");
    installDocStub();
    await nav.scrollToFile("src/ledger/balance.ts");
    expect(nav.pendingFile).toBeNull();
    expect(releaseFile).toHaveBeenCalledTimes(1);
  });
});

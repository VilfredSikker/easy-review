import { plugin } from "bun";
import { describe, expect, it, mock } from "bun:test";
import { compileModule } from "svelte/compiler";

plugin({
  name: "diff-list-runes",
  setup(build) {
    build.onLoad({ filter: /src\/lib\/(diffList\/diffLists|stores\/(commitList|diffFileCollapse|diffNav|diffScroll|diffSelection|expandedLines|findingsVisibility|referenceHighlight))\.svelte\.ts$/ }, async ({ path }) => {
      const ts = await Bun.file(path).text();
      const js = new Bun.Transpiler({ loader: "ts" }).transformSync(ts);
      return { contents: compileModule(js, { generate: "client", filename: path }).js.code, loader: "js" };
    });
  },
});

void mock.module("svelte/reactivity", () => import("../../../node_modules/svelte/src/reactivity/index-client.js"));

const { DiffLists } = await import("./diffLists.svelte");

describe("DiffLists", () => {
  it("keeps each list's commit list open until it is toggled", () => {
    const lists = new DiffLists();
    expect(lists.list("diff").commits.open).toBe(true);
    lists.list("diff").commits.toggle();
    expect(lists.list("diff").commits.open).toBe(false);
    expect(lists.list("tour").commits.open).toBe(true);
    lists.list("diff").commits.toggle();
    expect(lists.list("diff").commits.open).toBe(true);
  });

  it("keeps separate collapse, selection and scroll for each list", () => {
    const lists = new DiffLists();
    const diff = lists.list("diff");
    const tour = lists.list("tour");

    diff.collapse.collapse("src/ledger/posting.ts");
    diff.selection.begin(12, false, undefined, { file: "src/ledger/posting.ts", side: "new" });
    diff.selection.finish();
    diff.scroll.setScrollTop("1:branch", 840);
    diff.scroll.currentFilePath = "src/ledger/posting.ts";

    tour.collapse.collapse("src/ledger/accounts.ts");
    tour.selection.begin(3, false, undefined, { file: "src/ledger/accounts.ts", side: "old" });
    tour.scroll.setScrollTop("1:branch", 120);

    expect(diff.collapse.isCollapsed("src/ledger/posting.ts")).toBe(true);
    expect(diff.collapse.isCollapsed("src/ledger/accounts.ts")).toBe(false);
    expect(tour.collapse.isCollapsed("src/ledger/accounts.ts")).toBe(true);
    expect(tour.collapse.isCollapsed("src/ledger/posting.ts")).toBe(false);

    expect(diff.selection.selectionKey()).toBe("src/ledger/posting.ts:12-12:comment:new");
    expect(tour.selection.selectionKey()).toBe("src/ledger/accounts.ts:3-3:comment:old");
    tour.selection.clear();
    expect(diff.selection.hasSelection).toBe(true);

    expect(diff.scroll.getScrollTop("1:branch")).toBe(840);
    expect(tour.scroll.getScrollTop("1:branch")).toBe(120);
    expect(tour.scroll.currentFilePath).toBeNull();
  });

  it("keeps a list's state after it unmounts and mounts again", () => {
    const lists = new DiffLists();
    const unmount = lists.mount("diff", () => true);
    lists.list("diff").collapse.collapse("src/ledger/posting.ts");
    unmount();
    lists.mount("diff", () => true);
    expect(lists.list("diff").collapse.isCollapsed("src/ledger/posting.ts")).toBe(true);
  });

  it("names the shown list as the active diff", () => {
    const lists = new DiffLists();
    expect(lists.activeDiff()).toBe(lists.list("diff"));

    let tourShown = false;
    lists.mount("diff", () => !tourShown);
    const unmountTour = lists.mount("tour", () => tourShown);
    expect(lists.activeDiff()).toBe(lists.list("diff"));

    tourShown = true;
    expect(lists.activeDiff()).toBe(lists.list("tour"));

    unmountTour();
    expect(lists.activeDiff()).toBe(lists.list("diff"));
  });

  it("falls back to the last mounted list when none is shown", () => {
    const lists = new DiffLists();
    lists.mount("diff", () => false);
    lists.mount("tour", () => false);
    expect(lists.activeDiff()).toBe(lists.list("tour"));
  });
});

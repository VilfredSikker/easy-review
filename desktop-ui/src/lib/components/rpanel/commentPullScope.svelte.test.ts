// ADR 0187
import { plugin } from "bun";
import { describe, expect, it, mock } from "bun:test";
import { compileModule } from "svelte/compiler";

plugin({
  name: "comment-pull-scope-runes",
  setup(build) {
    build.onLoad({ filter: /commentPull(Scope|ScopeFixture)\.svelte\.ts$/ }, async ({ path }) => {
      const ts = await Bun.file(path).text();
      const js = new Bun.Transpiler({ loader: "ts" }).transformSync(ts);
      return { contents: compileModule(js, { generate: "client", filename: path }).js.code, loader: "js" };
    });
  },
});

void mock.module("svelte/reactivity", () => import("../../../../node_modules/svelte/src/reactivity/index-client.js"));

const { openPanels } = await import("./commentPullScopeFixture.svelte");

const PR = "0:northwind/ledger:7";
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

function enter() {
  const panels = openPanels(PR);
  panels.enterTab();
  panels.mount();
  return panels;
}

describe("auto pull across panel remounts", () => {
  it("does not pull again when the panel remounts on the same PR after a failure", async () => {
    const panels = enter();
    await settle();
    panels.unmount();
    panels.mount();
    await settle();
    expect(panels.pulls()).toBe(1);
    panels.unmount();
    panels.leaveTab();
  });

  it("pulls again after the reader leaves the PR's pages and returns", async () => {
    const panels = enter();
    await settle();
    panels.unmount();
    panels.leaveTab();
    panels.enterTab();
    panels.mount();
    await settle();
    expect(panels.pulls()).toBe(2);
    panels.unmount();
    panels.leaveTab();
  });

  it("pulls again after another PR was shown with no panel", async () => {
    const panels = enter();
    await settle();
    panels.unmount();
    panels.show("1:northwind/ledger:8");
    await settle();
    panels.show(PR);
    await settle();
    panels.mount();
    await settle();
    expect(panels.pulls()).toBe(2);
    panels.unmount();
    panels.leaveTab();
  });
});

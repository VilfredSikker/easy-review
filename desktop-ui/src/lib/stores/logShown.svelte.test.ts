import { plugin } from "bun";
import { describe, expect, it } from "bun:test";
import { compileModule } from "svelte/compiler";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";

plugin({
  name: "log-shown-runes",
  setup(build) {
    build.onLoad({ filter: /logShown(Fixture)?\.svelte\.ts$/ }, async ({ path }) => {
      const ts = await Bun.file(path).text();
      const js = new Bun.Transpiler({ loader: "ts" }).transformSync(ts);
      return { contents: compileModule(js, { generate: "client", filename: path }).js.code, loader: "js" };
    });
  },
});

const { showLogWhileOpen } = await import("./logShown.svelte");
const { logPage } = await import("./logShownFixture.svelte");

const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

function heldStore() {
  const held: ResourceKey[] = [];
  return {
    held,
    show: (key: ResourceKey) => {
      held.push(key);
      return () => {
        held.splice(held.indexOf(key), 1);
      };
    },
  };
}

describe("showLogWhileOpen", () => {
  it("holds the active tab's log(tab) only while the Log is open", async () => {
    const store = heldStore();
    const stop = showLogWhileOpen({ store, open: logPage.open, activeKey: logPage.activeKey });
    await settle();
    expect(store.held).toEqual([]);

    logPage.setOpen(true);
    await settle();
    expect(store.held).toEqual([{ kind: "log", tab: 1 }]);

    logPage.setKey(2);
    await settle();
    expect(store.held).toEqual([{ kind: "log", tab: 2 }]);

    logPage.setKey(null);
    await settle();
    expect(store.held).toEqual([]);

    logPage.setKey(3);
    await settle();
    expect(store.held).toEqual([{ kind: "log", tab: 3 }]);

    logPage.setOpen(false);
    await settle();
    expect(store.held).toEqual([]);

    logPage.setOpen(true);
    await settle();
    expect(store.held).toEqual([{ kind: "log", tab: 3 }]);
    stop();
    expect(store.held).toEqual([]);
  });
});

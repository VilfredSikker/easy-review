import { plugin } from "bun";
import { describe, expect, it } from "bun:test";
import { compileModule } from "svelte/compiler";
import type { ArchCompare } from "$lib/protocol/generated/ArchCompare";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import type { Command } from "$lib/protocol/generated/Command";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import { compareNote } from "./archText";
import { LEDGER_ROOT, ledgerCompare, ledgerMap } from "./archFixture";

plugin({
  name: "arch-view-runes",
  setup(build) {
    build.onLoad({ filter: /archView\.svelte\.ts$/ }, async ({ path }) => {
      const ts = await Bun.file(path).text();
      const js = new Bun.Transpiler({ loader: "ts" }).transformSync(ts);
      return { contents: compileModule(js, { generate: "client", filename: path }).js.code, loader: "js" };
    });
  },
});

const { ArchView } = await import("./archView.svelte");

function backend(map: ArchMap, fail: boolean) {
  const sent: Command[] = [];
  const resources = {
    read: (key: ResourceKey) => (key.kind === "arch_map" ? { key, version: 1, value: { kind: "arch_map" as const, ...map } } : undefined),
    send: (command: Command) => {
      sent.push(command);
      return fail ? Promise.reject(new Error("service down")) : Promise.resolve({ changed: [], created: "0" });
    },
  };
  return { sent, view: new ArchView({ resources }, () => ({ remote: "northwind/ledger", root: LEDGER_ROOT })) };
}

const release = ledgerMap.release!;
const notes = (view: InstanceType<typeof ArchView>) => compareNote(view.compare, release, view.compareAsked);

describe("ArchView compare", () => {
  it("offers the compare again when the send is rejected, and does not say it is extracting", async () => {
    const { sent, view } = backend({ ...ledgerMap, compare: null }, true);
    await view.toggleCompare();
    expect(sent.map((command) => command.kind)).toEqual(["compare_arch"]);
    expect(view.failure).toContain("service down");
    expect(view.compareAsked).toBe(false);
    expect(notes(view)).toBeNull();
    expect(view.canCompare).toBe(true);
    await view.compareAgain();
    expect(sent).toHaveLength(2);
  });

  it("hides the button while a sent compare runs", async () => {
    const { view } = backend({ ...ledgerMap, compare: null }, false);
    await view.toggleCompare();
    expect(view.compareAsked).toBe(true);
    expect(notes(view)).toBe(`Extracting ${release}…`);
    expect(view.canCompare).toBe(false);
  });

  it("offers the compare again when the service returns one with an error", () => {
    const failed: ArchCompare = { ...ledgerCompare, error: "release/v1.0.0 did not extract" };
    const { view } = backend({ ...ledgerMap, compare: failed }, false);
    view.compareOn = true;
    expect(notes(view)).toBe("release/v1.0.0 did not extract");
    expect(view.canCompare).toBe(true);
  });

  it("hides the button while the compare extracts or once it is drawn", () => {
    for (const compare of [{ ...ledgerCompare, extracting: true }, ledgerCompare]) {
      const { view } = backend({ ...ledgerMap, compare }, false);
      view.compareOn = true;
      expect(view.canCompare).toBe(false);
    }
  });
});

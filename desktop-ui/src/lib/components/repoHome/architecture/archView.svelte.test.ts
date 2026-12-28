import { plugin } from "bun";
import { describe, expect, it } from "bun:test";
import { compileModule } from "svelte/compiler";
import type { ArchCompare } from "$lib/protocol/generated/ArchCompare";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import type { Command } from "$lib/protocol/generated/Command";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { MapLens } from "./archState";
import { compareNote } from "./archText";
import { LEDGER_ROOT, ledgerCompare, ledgerInside, ledgerMap } from "./archFixture";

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

function backend(map: ArchMap, fail: boolean, shown: { lens: MapLens; pr: number | null } = { lens: "release", pr: null }) {
  const sent: Command[] = [];
  const resources = {
    read: (key: ResourceKey) => {
      if (key.kind === "arch_part") return key.part === "ledger-core" ? { key, version: 1, value: { kind: "arch_part" as const, ...ledgerInside } } : undefined;
      if (key.kind === "arch_files") return { key, version: 1, value: { kind: "arch_files" as const, query: key.query, files: [{ path: "src/payments/refund.ts", part: "payments" }], more: false } };
      return key.kind === "arch_map" ? { key, version: 1, value: { kind: "arch_map" as const, ...map } } : undefined;
    },
    send: (command: Command) => {
      sent.push(command);
      return fail ? Promise.reject(new Error("service down")) : Promise.resolve({ changed: [], created: "0" });
    },
  };
  return { sent, view: new ArchView({ resources }, () => ({ remote: "northwind/ledger", root: LEDGER_ROOT }), () => shown) };
}

const release = ledgerMap.release!;
const notes = (view: InstanceType<typeof ArchView>) => compareNote(view.compare, release, view.compareAsked);

describe("ArchView compare", () => {
  it("offers the compare again when the send is rejected, and does not say it is extracting", async () => {
    const { sent, view } = backend({ ...ledgerMap, compare: null }, true);
    await view.askCompare();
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
    await view.askCompare();
    expect(view.compareAsked).toBe(true);
    expect(notes(view)).toBe(`Extracting ${release}…`);
    expect(view.canCompare).toBe(false);
  });

  it("offers the compare again when the service returns one with an error", () => {
    const failed: ArchCompare = { ...ledgerCompare, error: "release/v1.0.0 did not extract" };
    const { view } = backend({ ...ledgerMap, compare: failed }, false);
    expect(notes(view)).toBe("release/v1.0.0 did not extract");
    expect(view.canCompare).toBe(true);
  });

  it("hides the button while the compare extracts or once it is drawn", () => {
    for (const compare of [{ ...ledgerCompare, extracting: true }, ledgerCompare]) {
      const { view } = backend({ ...ledgerMap, compare }, false);
        expect(view.canCompare).toBe(false);
    }
  });
});

describe("ArchView lens", () => {
  it("reads the lens and the PR from what the page shows", () => {
    expect(backend(ledgerMap, false, { lens: "docs", pr: null }).view.docs).toBe(true);
    expect(backend(ledgerMap, false, { lens: "docs", pr: null }).view.compareOn).toBe(false);
    expect(backend(ledgerMap, false, { lens: "pr", pr: 421 }).view.pr).toBe(421);
    expect(backend(ledgerMap, false, { lens: "map", pr: 421 }).view.pr).toBeNull();
  });

  it("holds no overlay for a PR whose head is not here", () => {
    const { view } = backend(ledgerMap, false, { lens: "pr", pr: 433 });
    expect(view.pr).toBeNull();
    expect(view.overlay).toBeNull();
    expect(view.firstPr()).toBe(421);
  });

  it("asks for the release compare once per map commit", async () => {
    const { sent, view } = backend({ ...ledgerMap, compare: null }, false);
    await view.askCompare();
    await view.askCompare();
    expect(sent.map((command) => command.kind)).toEqual(["compare_arch"]);
  });
});

describe("ArchView files and docs", () => {
  it("reads the file search for a query, and nothing without one", () => {
    const { view } = backend(ledgerMap, false);
    expect(view.files(null)).toBeNull();
    expect(view.files("refund")?.files).toEqual([{ path: "src/payments/refund.ts", part: "payments" }]);
  });

  it("asks the service to refresh the out-of-date docs, and sends nothing for none", async () => {
    const { sent, view } = backend(ledgerMap, false);
    await view.refreshDocs([]);
    await view.refreshDocs(["ledger-store"]);
    expect(sent).toEqual([{ kind: "refresh_knowledge", remote: "northwind/ledger", root: LEDGER_ROOT, docIds: ["ledger-store"] }]);
  });
});

describe("ArchView inside a part and exceptions", () => {
  it("reads a part's inside by its id, and nothing for no part", () => {
    const { view } = backend(ledgerMap, false);
    expect(view.inside(null)).toBeNull();
    expect(view.inside("ledger-core")?.folder).toBe("src/ledger-core");
    expect(view.inside("web")).toBeNull();
  });

  it("asks the service to mark a call on purpose and remembers it, or says why it could not", async () => {
    const done = backend(ledgerMap, false);
    await done.view.markOnPurpose("mobile", "x-svc-stripe");
    expect(done.sent).toEqual([{ kind: "mark_arch_exception", root: LEDGER_ROOT, from: "mobile", to: "x-svc-stripe" }]);
    expect(done.view.marked).toBe("mobile>x-svc-stripe");
    const failed = backend(ledgerMap, true);
    await failed.view.markOnPurpose("mobile", "x-svc-stripe");
    expect(failed.view.marked).toBeNull();
    expect(failed.view.failure).toContain("service down");
  });
});

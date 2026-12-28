import { describe, expect, it } from "bun:test";
import type { ArchEdge } from "$lib/protocol/generated/ArchEdge";
import type { ArchPart } from "$lib/protocol/generated/ArchPart";
import { prChange, releaseChange } from "./archChange";
import { archEdge, archFinding, ledgerCompare, ledgerLargeMap, ledgerMap, ledgerOverlay, ledgerPrOverlay } from "./archFixture";
import { BIG_METRICS, bypassKeys, layoutMap, lineWeight, META_LINE, METRICS, orderBands, OUTSIDE_ROW, outsideLabel, upwardOf, WRAP } from "./archLayout";
import { clipText, compareNote, joinNames, legendItems, mapStatus, metaRowCount, nameOf, overlayNote, partsText, referencesText, reviewTold, tileBadges, tileMeta } from "./archText";

const layout = layoutMap(ledgerMap);
const tiles = (held = layout) => held.bands.flatMap((band) => band.tiles);
const tile = (id: string, held = layout) => tiles(held).find((found) => found.id === id)!;
const line = (from: string, to: string, held = layout) => held.lines.find((found) => found.from === from && found.to === to)!;

const part = (id: string, layer: string, rank = 0): ArchPart => ({ id, label: id, layer, rank, files: 3, paths: [], docId: null, docFreshness: null, docCommitsSince: null });

function wideMap(count: number) {
  const parts = [part("top", "Top"), ...Array.from({ length: count }, (_, at) => part(`p${at}`, "Wide"))];
  const edges: ArchEdge[] = parts.slice(1).map((held) => archEdge("top", held.id, 2));
  return { parts, edges, findings: [] };
}

describe("layoutMap", () => {
  it("puts parts in one band per layer, in the order the map ranks them, and outside systems last", () => {
    expect(layout.bands.map((band) => band.label)).toEqual(["Front ends", "Service", "Domain", "Storage", OUTSIDE_ROW]);
    expect(layout.bands.map((band) => [...band.tiles.map((held) => held.id)].sort())).toEqual([
      ["cli", "mobile", "web"],
      ["api"],
      ["ledger-core", "payments"],
      ["ledger-store"],
      ["x-svc-postgres", "x-svc-stripe"],
    ]);
    expect(layout.bands.map((band) => band.count)).toEqual([3, 1, 2, 1, 2]);
    expect(layout.bands.at(-1)?.outside).toBe(true);
    expect(tile("x-svc-stripe").label).toBe("Stripe");
    expect(tile("x-svc-stripe").files).toBeNull();
  });

  it("stacks bands downward, each wrapping its tiles, and centres a short band under the widest", () => {
    const tops = layout.bands.map((band) => band.y);
    expect(tops).toEqual([...tops].sort((a, b) => a - b));
    for (const [at, band] of layout.bands.entries()) {
      for (const held of band.tiles) {
        expect(held.band).toBe(at);
        expect(held.y).toBeGreaterThan(band.y);
        expect(held.y + held.h).toBeLessThan(band.y + band.height);
      }
      if (at > 0) expect(band.y).toBeGreaterThan(layout.bands[at - 1].y + layout.bands[at - 1].height);
    }
    const front = layout.bands[0].tiles;
    expect(tile("api").x + METRICS.tileW / 2).toBe((front[0].x + front.at(-1)!.x + METRICS.tileW) / 2);
    expect(layout.width).toBeGreaterThanOrEqual(Math.max(...tiles().map((held) => held.x + held.w)));
    expect(layout.height).toBeGreaterThan(layout.bands.at(-1)!.y + layout.bands.at(-1)!.height);
  });

  it("wraps a layer wider than the wrap into more rows inside its band", () => {
    const wide = layoutMap(wideMap(WRAP + 3));
    const band = wide.bands[1];
    const rows = [...new Set(band.tiles.map((held) => held.y))];
    expect(rows).toHaveLength(2);
    expect(band.tiles.filter((held) => held.y === rows[0])).toHaveLength(WRAP);
    expect(band.tiles.filter((held) => held.y === rows[1])).toHaveLength(3);
    expect(band.y + band.height).toBeGreaterThan(rows[1] + METRICS.tileH);
    expect(wide.width).toBeLessThan((WRAP + 1) * (METRICS.tileW + METRICS.gapX) + 200);
  });

  it("draws a big map with smaller tiles", () => {
    const big = layoutMap(wideMap(24));
    expect(big.big).toBe(true);
    expect(tile("p0", big).w).toBe(BIG_METRICS.tileW);
    expect(layout.big).toBe(false);
  });

  it("draws one line per part edge, sized by references, and marks the port bypass", () => {
    expect(layout.lines).toHaveLength(ledgerMap.edges.length);
    const bypasses = layout.lines.filter((held) => held.bypass).map((held) => `${held.from}>${held.to}`);
    expect(bypasses).toEqual(["mobile>x-svc-stripe"]);
    const down = line("web", "api");
    expect(down.kind).toBe("down");
    expect(down.start.y).toBe(tile("web").y + tile("web").h);
    expect(down.end.y).toBe(tile("api").y);
    expect(down.path.startsWith(`M ${down.start.x} ${down.start.y} C`)).toBe(true);
    expect(down.label).toBe("Web app to API service, 40 references");
    expect(down.weight).toBeGreaterThan(line("mobile", "x-svc-stripe").weight);
    expect(lineWeight(0)).toBe(1);
    expect(lineWeight(1_000_000)).toBe(3.2);
  });

  it("spreads the ends that meet one side of a tile, in the order of the tiles they come from", () => {
    const into = ["web", "cli", "mobile"].map((from) => line(from, "api").end.x);
    expect(new Set(into).size).toBe(3);
    const byCaller = ["web", "cli", "mobile"].sort((a, b) => tile(a).x - tile(b).x).map((from) => line(from, "api").end.x);
    expect(byCaller).toEqual([...byCaller].sort((a, b) => a - b));
    const api = tile("api");
    for (const x of into) {
      expect(x).toBeGreaterThan(api.x);
      expect(x).toBeLessThan(api.x + api.w);
    }
  });

  it("orders each band by its neighbours so calls stay short", () => {
    const crossed = orderBands(
      [
        { key: "a", label: "A", outside: false, ids: ["a1", "a2"] },
        { key: "b", label: "B", outside: false, ids: ["b1", "b2"] },
      ],
      [
        archEdge("a1", "b2", 1),
        archEdge("a2", "b1", 1),
      ],
    );
    const [top, bottom] = crossed.map((band) => band.ids);
    expect(bottom.indexOf("b2") < bottom.indexOf("b1")).toBe(top.indexOf("a1") < top.indexOf("a2"));
    expect(layout.bands[2].tiles.map((held) => held.id)).toEqual(["ledger-core", "payments"]);
    expect(tile("ledger-store").x).toBe(tile("api").x);
  });

  it("gives upward and sideways calls their own kind and shape", () => {
    const parts = [part("ui", "Top"), part("ui2", "Top"), part("core", "Bottom")];
    const shaped = layoutMap({
      parts,
      edges: [
        archEdge("core", "ui", 1),
        archEdge("ui", "ui2", 1),
      ],
      findings: [],
    });
    const up = line("core", "ui", shaped);
    expect(up.kind).toBe("up");
    expect(up.start.y).toBe(tile("core", shaped).y);
    expect(up.end.y).toBe(tile("ui", shaped).y + tile("ui", shaped).h);
    const side = line("ui", "ui2", shaped);
    expect(side.kind).toBe("side");
    expect(side.start.y).toBe(tile("ui", shaped).y);
    expect(side.end.y).toBe(tile("ui2", shaped).y);
    expect(shaped.bounds.y).toBeLessThan(0);
  });

  it("bounds every tile and every curve, so Fit shows the whole map", () => {
    for (const held of tiles()) {
      expect(held.x).toBeGreaterThanOrEqual(layout.bounds.x);
      expect(held.x + held.w).toBeLessThanOrEqual(layout.bounds.x + layout.bounds.width);
    }
    expect(layout.bounds.width).toBeGreaterThanOrEqual(layout.width);
  });

  it("adds the PR's new edges and bypasses, and keeps a known edge's references", () => {
    const withPr = layoutMap({
      ...ledgerMap,
      addedEdges: ledgerOverlay.newEdges,
      addedBypasses: [archEdge("cli", "x-disk", 1), archEdge("web", "api", 1)],
    });
    const added = withPr.lines.filter((held) => held.added).map((held) => `${held.from}>${held.to}`);
    expect(added.sort()).toEqual(["cli>x-disk", "payments>ledger-store", "web>api"]);
    expect(line("web", "api", withPr).references).toBe(40);
    expect(withPr.bands.at(-1)?.tiles.map((held) => held.id)).toContain("x-disk");
    expect(line("cli", "x-disk", withPr).bypass).toBe(true);
  });

  it("orders bands by the rank the map gives each layer, whatever order its parts arrive in", () => {
    const ranked = layoutMap({ parts: [part("store", "Storage", 2), part("web", "Front ends", 0), part("api", "Service", 1)], edges: [], findings: [] });
    expect(ranked.bands.map((band) => band.label)).toEqual(["Front ends", "Service", "Storage"]);
  });

  it("lays out nothing for an empty map and puts a part with no layer in its own band", () => {
    expect(layoutMap({ parts: [], edges: [], findings: [] })).toMatchObject({ bands: [], lines: [], width: 0, height: 0 });
    const loose = layoutMap({ parts: [{ ...ledgerMap.parts[0], layer: "" }], edges: [], findings: [] });
    expect(loose.bands.map((band) => band.label)).toEqual(["Unlayered"]);
  });

  it("keeps band keys and part ids unique when a map repeats them", () => {
    const odd = layoutMap({
      parts: [{ ...ledgerMap.parts[0], layer: OUTSIDE_ROW }, { ...ledgerMap.parts[0], label: "again" }],
      edges: [archEdge("web", "x-disk", 1)],
      findings: [],
    });
    expect(odd.bands.map((band) => band.key)).toEqual([`layer:${OUTSIDE_ROW}`, "outside"]);
    expect(odd.bands[0].tiles.map((held) => held.label)).toEqual(["Web app"]);
  });

  it("skips an edge from a part to itself", () => {
    const self = layoutMap({ parts: ledgerMap.parts, edges: [archEdge("api", "api", 3)], findings: [] });
    expect(self.lines).toEqual([]);
  });

  it("crosses the Front ends to Edge calls on the 40-part map only where two parts share both targets", () => {
    const large = layoutMap({ ...ledgerLargeMap, layersDeclared: true });
    const between = large.lines.filter((held) => tile(held.from, large).band === 0 && tile(held.to, large).band === 1);
    const x = (id: string) => tile(id, large).x;
    let crossed = 0;
    for (const [at, a] of between.entries()) {
      for (const b of between.slice(at + 1)) if ((x(a.from) - x(b.from)) * (x(a.to) - x(b.to)) < 0) crossed++;
    }
    expect(between.length).toBe(7);
    expect(crossed).toBeLessThanOrEqual(1);
  });

  it("lays out the same map identically whatever order its parts and calls arrive in", () => {
    const shuffled = <T,>(list: readonly T[], seed: number): T[] => {
      const out = [...list];
      let state = seed;
      for (let at = out.length - 1; at > 0; at--) {
        state = (state * 1103515245 + 12345) % 2147483648;
        const other = state % (at + 1);
        [out[at], out[other]] = [out[other], out[at]];
      }
      return out;
    };
    const shape = (held: ReturnType<typeof layoutMap>) => ({
      tiles: tiles(held).map(({ id, x, y }) => [id, x, y]).sort(),
      lines: held.lines.map(({ key, path }) => [key, path]).sort(),
      bounds: held.bounds,
    });
    const first = shape(layoutMap(ledgerLargeMap));
    for (const seed of [1, 7, 42]) {
      expect(shape(layoutMap({ ...ledgerLargeMap, parts: shuffled(ledgerLargeMap.parts, seed), edges: shuffled(ledgerLargeMap.edges, seed + 1) }))).toEqual(first);
    }
  });

  it("lays out 40 parts and 120 calls quickly", () => {
    const layers = ["Front ends", "Edge", "Service", "Domain", "Storage"];
    const parts = Array.from({ length: 40 }, (_, at) => part(`p${at}`, layers[at % layers.length]));
    const edges: ArchEdge[] = Array.from({ length: 120 }, (_, at) => archEdge(`p${at % 40}`, `p${((at % 40) + 1 + Math.floor(at / 40) * 5) % 40}`, 1 + (at % 9)));
    const started = performance.now();
    const big = layoutMap({ parts, edges, findings: [] });
    expect(performance.now() - started).toBeLessThan(250);
    expect(big.lines).toHaveLength(120);
  });

  it("lays out 200 parts and 1000 calls quickly", () => {
    const layers = ["Front ends", "Edge", "Service", "Domain", "Storage"];
    const parts = Array.from({ length: 200 }, (_, at) => part(`p${at}`, layers[at % layers.length], at % layers.length));
    const edges: ArchEdge[] = Array.from({ length: 1000 }, (_, at) => {
      const from = (at * 7) % 200;
      return archEdge(`p${from}`, `p${(from + 1 + 5 * ((at * 13) % 40)) % 200}`, 1 + (at % 9));
    });
    layoutMap({ parts, edges, findings: [] });
    const started = performance.now();
    const big = layoutMap({ parts, edges, findings: [] });
    expect(performance.now() - started).toBeLessThan(400);
    expect(big.bands).toHaveLength(5);
  });
});

describe("hidden layers and calls", () => {
  it("leaves a hidden layer's band out but still lists every layer", () => {
    const hidden = layoutMap({ ...ledgerMap, hide: ["Front ends", OUTSIDE_ROW] });
    expect(hidden.bands.map((band) => band.label)).toEqual(["Service", "Domain", "Storage"]);
    expect(hidden.layers).toEqual(["Front ends", "Service", "Domain", "Storage", OUTSIDE_ROW]);
    expect(hidden.lines.some((drawn) => drawn.from === "web")).toBe(false);
  });

  it("keeps every call with its port, drawn or not", () => {
    const { calls } = layoutMap({ ...ledgerMap, hide: ["Front ends"], addedEdges: ledgerOverlay.newEdges });
    expect(calls).toHaveLength(ledgerMap.edges.length + 1);
    expect(calls.find((call) => call.from === "mobile" && call.to === "x-svc-stripe")).toMatchObject({ bypass: true, port: "payments" });
    expect(calls.find((call) => call.from === "payments" && call.to === "ledger-store")).toMatchObject({ added: true, bypass: false, port: null });
  });
});

describe("determinism", () => {
  it("lays the same map out the same way every time", () => {
    expect(JSON.stringify(layoutMap(ledgerLargeMap))).toBe(JSON.stringify(layoutMap(ledgerLargeMap)));
    expect(JSON.stringify(layoutMap({ ...ledgerLargeMap, metaRows: 3 }))).toBe(JSON.stringify(layoutMap({ ...ledgerLargeMap, metaRows: 3 })));
  });
});

describe("bypassKeys", () => {
  it("reads the call a port bypass names, not its wording", () => {
    const keys = bypassKeys([
      ...ledgerMap.findings,
      archFinding({ kind: "port_bypass", summary: "Reaches x-svc-postgres without going through ledger-store", parts: ["api"] }),
    ]);
    expect([...keys]).toEqual(["mobile\u0000x-svc-stripe"]);
  });

  it("ignores an edge on a finding that is not a port bypass", () => {
    const keys = bypassKeys([archFinding({ kind: "layering", summary: "The layers hold", edge: { from: "web", to: "api" } })]);
    expect(keys.size).toBe(0);
  });
});

describe("outsideLabel", () => {
  it("names the outside systems the extractor knows", () => {
    expect(["x-disk", "x-net", "x-ipc", "x-proc-git", "x-svc-stripe", "postgres"].map((id) => outsideLabel(id))).toEqual([
      "Disk",
      "Network",
      "IPC",
      "git process",
      "Stripe",
      "postgres",
    ]);
  });

  it("prefers the name the extractor gave an outside system over its id", () => {
    expect(outsideLabel("x-svc-gcp", "Google Cloud")).toBe("Google Cloud");
    expect(outsideLabel("x-svc-google-cloud", null)).toBe("Google-cloud");
    expect(outsideLabel("x-disk", "files on disk")).toBe("Files on disk");
    expect(outsideLabel("x-svc-icloud", "iCloud")).toBe("iCloud");
    expect(outsideLabel("x-proc-git", "git")).toBe("git process");
    expect(outsideLabel("x-proc-other", "other processes")).toBe("Other processes");
    expect(outsideLabel("x-net", " ")).toBe("Network");
  });

  it("labels an outside tile from the map's systems", () => {
    const named = layoutMap({ ...ledgerMap, systems: [{ id: "x-svc-postgres", name: "Postgres (primary)" }] });
    expect(tile("x-svc-postgres", named).label).toBe("Postgres (primary)");
    expect(tile("x-svc-stripe", named).label).toBe("Stripe");
  });
});

const pr = prChange(ledgerOverlay, ledgerMap);
const release = releaseChange(ledgerCompare, ledgerMap);

describe("tile meta", () => {
  const none = { change: null, docs: false };

  it("shows the file count, or one row per badge in that badge's own tone", () => {
    expect(tileMeta(tile("payments"), none)).toEqual({ rows: [{ text: "77 files", tone: null }], title: "77 files" });
    expect(tileMeta(tile("x-svc-stripe"), none).rows).toEqual([{ text: "outside system", tone: null }]);
    expect(tileMeta(tile("payments"), { change: pr, docs: true })).toEqual({
      rows: [
        { text: "changed, 6 files", tone: "risk-med" },
        { text: "doc aging", tone: "warning" },
      ],
      title: "changed, 6 files, doc aging",
    });
    expect(tileMeta(tile("payments"), { change: release, docs: false })).toEqual({
      rows: [{ text: "was in Service", tone: "warning" }],
      title: "was in Service at release/v1.0.0",
    });
  });

  it("makes room for one row per lens that is on", () => {
    expect(metaRowCount(none)).toBe(1);
    expect(metaRowCount({ ...none, docs: true })).toBe(1);
    expect(metaRowCount({ change: pr, docs: true })).toBe(2);
    expect(metaRowCount({ change: release, docs: false })).toBe(1);
    const tall = layoutMap({ ...ledgerMap, metaRows: 3 });
    expect(tile("payments", tall).h).toBe(METRICS.tileH + 2 * META_LINE);
    expect(tall.metaRows).toBe(3);
    expect(layout.metaRows).toBe(1);
  });

  it("clips long text with an ellipsis", () => {
    expect(clipText("ledger-core", 20)).toBe("ledger-core");
    expect(clipText("reconciliation-service", 10)).toBe("reconcili…");
  });
});

describe("tile badges", () => {
  const none = { change: null, docs: false };

  it("shows nothing but the file count with every overlay off", () => {
    expect(tileBadges(tile("payments"), none)).toEqual([]);
  });

  it("marks the parts a PR adds, changes and makes import a change", () => {
    const change = prChange(ledgerPrOverlay, ledgerMap);
    const drawn = layoutMap({ ...ledgerMap, parts: [...ledgerMap.parts, ...change.extraParts] });
    expect(tileBadges(tile("payments"), { ...none, change })[0].text).toBe("changed, 6 files");
    expect(tileBadges(tile("web"), { ...none, change })[0].text).toBe("imports a changed part");
    expect(tileBadges(tile("refund-queue", drawn), { ...none, change })[0]).toEqual({ text: "new in #421, 9 files", short: "new in #421, 9 files", tone: "success" });
  });

  it("shows doc freshness, or that a part has no doc", () => {
    expect(tileBadges(tile("ledger-store"), { ...none, docs: true }).map((badge) => badge.text)).toEqual(["doc out of date"]);
    expect(tileBadges(tile("web"), { ...none, docs: true }).map((badge) => badge.text)).toEqual(["no doc"]);
    expect(tileBadges({ ...tile("payments"), freshness: null }, { ...none, docs: true }).map((badge) => badge.text)).toEqual(["doc freshness unknown"]);
    expect(tileBadges(tile("x-svc-stripe"), { ...none, docs: true })).toEqual([]);
  });

  it("shows what changed since the release", () => {
    const drawn = layoutMap({ ...ledgerMap, parts: [...ledgerMap.parts, ...release.extraParts] });
    expect(tileBadges(tile("mobile"), { ...none, change: release })[0].text).toBe("new since v1.0.0");
    expect(tileBadges(tile("payments"), { ...none, change: release })[0].text).toBe("was in Service at release/v1.0.0");
    expect(tileBadges(tile("batch", drawn), { ...none, change: release })[0]).toMatchObject({ text: "gone since release/v1.0.0", tone: "neutral" });
    expect(drawn.bands.find((band) => band.tiles.some((held) => held.id === "batch"))?.label).toBe("Service");
  });
});

describe("notes", () => {
  it("says what the map, overlay and compare are doing", () => {
    expect(mapStatus(ledgerMap)).toBe("Map extracted at 4f2c9a1 · no agent involved");
    expect(mapStatus({ ...ledgerMap, commit: null })).toBe("No map extracted yet");
    expect(overlayNote({ ...ledgerOverlay, available: false, unavailableReason: null })).toBe(
      "PR #421 is not available here. Open the PR to fetch it.",
    );
    expect(overlayNote(ledgerOverlay)).toBeNull();
    expect(compareNote(null, "release/v1.0.0", true)).toBe("Extracting release/v1.0.0…");
    expect(compareNote(null, "release/v1.0.0", false)).toBeNull();
    expect(joinNames(["payments", "API service", "CLI"])).toBe("payments, API service and CLI");
  });
});

describe("panel wording", () => {
  it("names parts and outside systems, and counts calls", () => {
    expect(nameOf("api", ledgerMap)).toBe("API service");
    expect(nameOf("x-svc-stripe", ledgerMap)).toBe("Stripe");
    expect([partsText(1), partsText(3), referencesText(1), referencesText(40)]).toEqual(["1 part", "3 parts", "1 reference", "40 references"]);
  });

  it("says what a PR's review is told, or nothing when it changes no part", () => {
    expect(reviewTold(ledgerOverlay, ledgerMap)).toBe(
      "PR #421 changes payments and API service. Its review reads their docs and is told that Web app, CLI and Mobile app import them.",
    );
    expect(reviewTold({ ...ledgerOverlay, importing: [] }, ledgerMap)).toBe("PR #421 changes payments and API service. Its review reads their docs.");
    expect(reviewTold({ ...ledgerOverlay, touched: [] }, ledgerMap)).toBeNull();
  });

  it("keys the legend to the lens", () => {
    expect(legendItems("map").map((item) => item.text)).toContain("Skips a declared port");
    expect(legendItems("pr").map((item) => item.text)).toEqual([
      "New in the PR",
      "Changed by the PR",
      "Imports a changed part",
      "New call",
      "New call that breaks a rule",
      "Removed call",
    ]);
    expect(legendItems("release").map((item) => item.text)).toContain("Gone");
    expect(legendItems("docs").map((item) => item.text)).toEqual(["Doc current", "Doc aging", "Doc out of date", "Skips a declared port"]);
  });
});

describe("upward calls", () => {
  const up = archEdge("ledger-store", "api", 1, { direction: "up", sites: [{ path: "src/ledger-store/hooks.ts", line: 8 }] });
  const withUp = (layersDeclared: boolean, over: Partial<ArchEdge> = {}) =>
    layoutMap({ ...ledgerMap, layersDeclared, edges: [...ledgerMap.edges, { ...up, ...over }] });

  it("breaks a rule only when the layers are declared", () => {
    expect(upwardOf(up, true)).toBe("breaks");
    expect(upwardOf(up, false)).toBe("points");
    expect(upwardOf({ ...up, allowed: true }, true)).toBeNull();
    expect(upwardOf({ ...up, direction: "side" }, true)).toBeNull();
  });

  it("carries the call's direction, sites and wording onto the call and its line", () => {
    const held = withUp(true);
    expect(held.calls.find((call) => call.from === "ledger-store" && call.to === "api")).toMatchObject({ upward: "breaks", sites: up.sites });
    expect(line("ledger-store", "api", held)).toMatchObject({ upward: "breaks" });
    expect(line("ledger-store", "api", held).label).toBe("ledger-store to API service, goes up a layer, 1 reference");
    expect(line("ledger-store", "api", withUp(false)).label).toContain("points up a layer");
    expect(line("web", "api", held).upward).toBeNull();
  });

  it("flags the tile that makes a rule-breaking call, red over amber", () => {
    expect(tile("mobile").flag).toBe("breaks");
    expect(tile("web").flag).toBeNull();
    expect(tile("x-svc-stripe").flag).toBeNull();
    expect(tile("ledger-store", withUp(true)).flag).toBe("breaks");
    expect(tile("ledger-store", withUp(false)).flag).toBe("points");
    expect(tile("ledger-store", withUp(false, { allowed: true })).flag).toBeNull();
  });
});

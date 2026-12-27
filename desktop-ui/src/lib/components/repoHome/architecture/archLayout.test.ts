import { describe, expect, it } from "bun:test";
import { archEdge, archFinding, ledgerCompare, ledgerMap, ledgerOverlay } from "./archFixture";
import { bypassKeys, layoutMap, OUTSIDE_ROW, outsideLabel, TILE_H, TILE_W } from "./archLayout";
import { compareNote, joinNames, mapStatus, overlayNote, tileBadges } from "./archText";

const layout = layoutMap(ledgerMap);
const tile = (id: string) => layout.rows.flatMap((row) => row.tiles).find((held) => held.id === id)!;

describe("layoutMap", () => {
  it("puts parts in one row per layer, in the order the map ranks them, and outside systems last", () => {
    expect(layout.rows.map((row) => row.label)).toEqual(["Front ends", "Service", "Domain", "Storage", OUTSIDE_ROW]);
    expect(layout.rows.map((row) => row.tiles.map((held) => held.id))).toEqual([
      ["web", "cli", "mobile"],
      ["api"],
      ["ledger-core", "payments"],
      ["ledger-store"],
      ["x-svc-postgres", "x-svc-stripe"],
    ]);
    expect(layout.rows.at(-1)?.outside).toBe(true);
    expect(tile("x-svc-stripe").label).toBe("stripe");
    expect(tile("x-svc-stripe").files).toBeNull();
  });

  it("stacks rows downward and centres a short row under the widest", () => {
    const ys = layout.rows.map((row) => row.y);
    expect(ys).toEqual([...ys].sort((a, b) => a - b));
    expect(new Set(ys).size).toBe(ys.length);
    expect(tile("api").x).toBe(tile("cli").x);
    expect(tile("web").x + TILE_W).toBeLessThan(tile("cli").x);
    expect(layout.height).toBe(layout.rows.at(-1)!.y + TILE_H + 16);
    expect(layout.width).toBeGreaterThanOrEqual(tile("mobile").x + TILE_W);
  });

  it("draws one line per part edge and marks the port bypass", () => {
    expect(layout.lines).toHaveLength(ledgerMap.edges.length);
    const bypasses = layout.lines.filter((line) => line.bypass).map((line) => `${line.from}>${line.to}`);
    expect(bypasses).toEqual(["mobile>x-svc-stripe"]);
    const down = layout.lines.find((line) => line.from === "web")!;
    expect(down.path.startsWith(`M ${tile("web").x + TILE_W / 2} ${tile("web").y + TILE_H}`)).toBe(true);
    expect(down.label).toBe("Web app to API service");
  });

  it("adds the PR's new edges and bypasses, and keeps a known edge's references", () => {
    const withPr = layoutMap({
      ...ledgerMap,
      addedEdges: ledgerOverlay.newEdges,
      addedBypasses: [archEdge("cli", "x-disk", 1), archEdge("web", "api", 1)],
    });
    const added = withPr.lines.filter((line) => line.added).map((line) => `${line.from}>${line.to}`);
    expect(added.sort()).toEqual(["cli>x-disk", "payments>ledger-store", "web>api"]);
    expect(withPr.lines.find((line) => line.from === "web")?.references).toBe(40);
    expect(withPr.rows.at(-1)?.tiles.map((held) => held.id)).toContain("x-disk");
    expect(withPr.lines.find((line) => line.to === "x-disk")?.bypass).toBe(true);
  });

  it("lays out nothing for an empty map and puts a part with no layer in its own row", () => {
    expect(layoutMap({ parts: [], edges: [], findings: [] })).toMatchObject({ rows: [], lines: [], height: 0 });
    const loose = layoutMap({ parts: [{ ...ledgerMap.parts[0], layer: "" }], edges: [], findings: [] });
    expect(loose.rows.map((row) => row.label)).toEqual(["Unlayered"]);
  });

  it("keeps row keys and part ids unique when a map repeats them", () => {
    const odd = layoutMap({
      parts: [{ ...ledgerMap.parts[0], layer: OUTSIDE_ROW }, { ...ledgerMap.parts[0], label: "again" }],
      edges: [archEdge("web", "x-disk", 1)],
      findings: [],
    });
    expect(odd.rows.map((row) => row.key)).toEqual([`layer:${OUTSIDE_ROW}`, "outside"]);
    expect(odd.rows[0].tiles.map((held) => held.label)).toEqual(["Web app"]);
  });

  it("skips an edge from a part to itself", () => {
    const self = layoutMap({ parts: ledgerMap.parts, edges: [archEdge("api", "api", 3)], findings: [] });
    expect(self.lines).toEqual([]);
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
    expect(["x-disk", "x-net", "x-ipc", "x-proc-git", "x-svc-stripe", "postgres"].map(outsideLabel)).toEqual([
      "Disk",
      "Network",
      "IPC",
      "git process",
      "stripe",
      "postgres",
    ]);
  });
});

describe("tile badges", () => {
  const none = { overlay: null, docs: false, compare: null };

  it("shows nothing but the file count with every overlay off", () => {
    expect(tileBadges(tile("payments"), none)).toEqual([]);
  });

  it("marks changed and importing parts for an available PR only", () => {
    expect(tileBadges(tile("payments"), { ...none, overlay: ledgerOverlay })[0].text).toBe("changed in PR #421");
    expect(tileBadges(tile("web"), { ...none, overlay: ledgerOverlay })[0].text).toBe("imports a changed part");
    expect(tileBadges(tile("payments"), { ...none, overlay: { ...ledgerOverlay, available: false } })).toEqual([]);
  });

  it("shows doc freshness, or that a part has no doc", () => {
    expect(tileBadges(tile("ledger-store"), { ...none, docs: true }).map((badge) => badge.text)).toEqual(["doc out of date"]);
    expect(tileBadges(tile("web"), { ...none, docs: true }).map((badge) => badge.text)).toEqual(["no doc"]);
    expect(tileBadges(tile("x-svc-stripe"), { ...none, docs: true })).toEqual([]);
  });

  it("shows what changed since the release", () => {
    expect(tileBadges(tile("mobile"), { ...none, compare: ledgerCompare })[0].text).toBe("new since release/v1.0.0");
    expect(tileBadges(tile("payments"), { ...none, compare: ledgerCompare })[0].text).toBe("was Service in release/v1.0.0");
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

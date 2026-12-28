import { describe, expect, it } from "bun:test";
import { archRoute, archState, CLEAR, EMPTY_STATE, escapePatch, leavePart, openPart, parseEdge, patched, replacesHistory, select, selectEdge, toggled } from "./archState";

describe("archState", () => {
  it("reads every param of the map page", () => {
    expect(
      archState({ part: "api", trace: "down", lens: "pr", pr: "421", hide: "Front ends,Outside systems", only: "port_bypass,nope", q: "led" }),
    ).toEqual({
      part: "api",
      edge: null,
      trace: "down",
      open: null,
      lens: "pr",
      pr: 421,
      hide: ["Front ends", "Outside systems"],
      only: ["port_bypass"],
      q: "led",
      full: false,
    });
    expect(archState({ full: "1" }).full).toBe(true);
    expect(archState({ full: "yes" }).full).toBe(false);
  });

  it("lets a selected call win over a part, and drops what does not parse", () => {
    expect(archState({ part: "api", edge: "mobile>x-svc-stripe", trace: "up" })).toMatchObject({
      part: null,
      edge: { from: "mobile", to: "x-svc-stripe" },
      trace: null,
    });
    expect(archState({ edge: ">api", lens: "graph", pr: "421" })).toEqual(EMPTY_STATE);
    expect(archState({ lens: "pr", pr: "four" }).pr).toBeNull();
    expect(archState({ trace: "down" }).trace).toBeNull();
  });

  it("splits a call at its first arrow", () => {
    expect(parseEdge("a>b>c")).toEqual({ from: "a", to: "b>c" });
    expect(parseEdge("a>")).toBeNull();
    expect(parseEdge(undefined)).toBeNull();
  });

  it("round-trips through a route", () => {
    const state = archState({ edge: "web>api", lens: "pr", pr: "421", hide: "Storage", only: "central_part", q: "web", full: "1" });
    expect(archState(archRoute("ledger", state))).toEqual(state);
    const inside = archState({ part: "ledger-core/posting", open: "ledger-core" });
    expect(inside).toMatchObject({ part: "ledger-core/posting", open: "ledger-core" });
    expect(archState(archRoute("ledger", inside))).toEqual(inside);
    expect(archRoute("ledger", EMPTY_STATE)).toEqual({ to: "repo", project: "ledger", page: "architecture" });
  });
});

describe("patched", () => {
  const at = { ...EMPTY_STATE, part: "api", trace: "down" as const };

  it("keeps the part when only the trace changes, and drops the trace with the part", () => {
    expect(patched(at, { trace: "up" })).toMatchObject({ part: "api", trace: "up" });
    expect(patched(at, select("web"))).toMatchObject({ part: "web", trace: null });
    expect(patched(at, CLEAR)).toMatchObject({ part: null, edge: null, trace: null });
  });

  it("swaps a part for a call", () => {
    expect(patched(at, selectEdge({ from: "web", to: "api" }))).toMatchObject({ part: null, edge: { from: "web", to: "api" }, trace: null });
  });

  it("keeps full screen across a selection and a lens", () => {
    const full = { ...EMPTY_STATE, full: true };
    expect(patched(full, select("api")).full).toBe(true);
    expect(patched(full, { ...CLEAR, lens: "docs" }).full).toBe(true);
  });

  it("drops the selection when the opened part changes, unless the patch picks one", () => {
    expect(patched(at, openPart("ledger-core"))).toMatchObject({ open: "ledger-core", part: null, trace: null });
    expect(patched({ ...at, open: "ledger-core" }, leavePart("api"))).toMatchObject({ open: null, part: "api" });
    expect(patched({ ...at, open: "ledger-core" }, { q: "web" })).toMatchObject({ open: "ledger-core", part: "api" });
  });

  it("forgets the PR when the lens leaves it", () => {
    expect(patched({ ...EMPTY_STATE, lens: "pr", pr: 421 }, { lens: "docs" }).pr).toBeNull();
  });
});

describe("replacesHistory", () => {
  it("replaces for the chips and the search box, and pushes for the rest", () => {
    expect(replacesHistory({ q: "web" })).toBe(true);
    expect(replacesHistory({ hide: [], only: [] })).toBe(true);
    expect(replacesHistory({ only: [], part: null, edge: null, trace: null })).toBe(true);
    expect(replacesHistory({ only: [], part: "api" })).toBe(false);
    expect(replacesHistory({ part: null, edge: null, trace: null })).toBe(false);
    expect(replacesHistory({ lens: "docs" })).toBe(false);
    expect(replacesHistory({ full: true })).toBe(false);
  });

  it("toggles an item in a list", () => {
    expect(toggled(["a", "b"], "a")).toEqual(["b"]);
    expect(toggled(["a"], "b")).toEqual(["a", "b"]);
  });
});

describe("escapePatch", () => {
  it("closes the selection, then the opened part, then full screen", () => {
    const deep = { ...EMPTY_STATE, full: true, open: "ledger-core", part: "ledger-core/posting" };
    expect(escapePatch(deep)).toEqual(CLEAR);
    expect(escapePatch(patched(deep, CLEAR))).toEqual({ open: null });
    expect(escapePatch(patched(patched(deep, CLEAR), { open: null }))).toEqual({ full: false });
  });

  it("clears the selection first, then leaves full screen, then has nothing to close", () => {
    const full = { ...EMPTY_STATE, full: true, part: "api" };
    expect(escapePatch(full)).toEqual(CLEAR);
    expect(escapePatch(patched(full, CLEAR))).toEqual({ full: false });
    expect(escapePatch({ ...EMPTY_STATE, edge: { from: "web", to: "api" } })).toEqual(CLEAR);
    expect(escapePatch(EMPTY_STATE)).toBeNull();
  });
});

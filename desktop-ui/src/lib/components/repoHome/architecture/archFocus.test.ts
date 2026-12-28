import { describe, expect, it } from "bun:test";
import { callsOf, focusOf, reach } from "./archFocus";
import { bypassPorts } from "./archLayout";
import { lineKey } from "./archRoute";
import { EMPTY_STATE } from "./archState";
import { ledgerMap } from "./archFixture";

const links = ledgerMap.edges;
const bypassed = new Map([...bypassPorts(ledgerMap.findings).keys()].map((key) => {
  const [from, to] = key.split("\u0000");
  return [key, { from, to }];
}));
const focus = (state: Partial<typeof EMPTY_STATE>) => focusOf({ ...EMPTY_STATE, ...state }, links, ledgerMap.findings, bypassed);

describe("focusOf", () => {
  it("is nothing with nothing selected", () => {
    expect(focus({})).toBeNull();
  });

  it("keeps a part's callers and callees", () => {
    const held = focus({ part: "api" })!;
    expect([...held.parts].sort()).toEqual(["api", "cli", "ledger-core", "mobile", "payments", "web"]);
    expect(held.edges.has(lineKey("web", "api"))).toBe(true);
    expect(held.edges.has(lineKey("ledger-core", "ledger-store"))).toBe(false);
  });

  it("widens to the whole chain down or up", () => {
    expect([...focus({ part: "api", trace: "down" })!.parts].sort()).toEqual([
      "api", "ledger-core", "ledger-store", "payments", "x-svc-postgres", "x-svc-stripe",
    ]);
    expect([...focus({ part: "ledger-core", trace: "up" })!.parts].sort()).toEqual(["api", "cli", "ledger-core", "mobile", "web"]);
  });

  it("keeps a selected call's two ends", () => {
    const held = focus({ edge: { from: "web", to: "api" } })!;
    expect([...held.parts]).toEqual(["web", "api"]);
    expect([...held.edges]).toEqual([lineKey("web", "api")]);
  });

  it("keeps what the chosen findings name", () => {
    const held = focus({ only: ["port_bypass"] })!;
    expect([...held.parts].sort()).toEqual(["mobile", "payments", "x-svc-stripe"]);
    expect([...held.edges]).toEqual([lineKey("mobile", "x-svc-stripe")]);
    expect([...focus({ only: ["central_part", "unreferenced_folder"] })!.parts].sort()).toEqual(["api", "ledger-store"]);
  });

  it("keeps the upward calls when the layers chip is on", () => {
    const upward = new Map([[lineKey("ledger-store", "api"), { from: "ledger-store", to: "api" }]]);
    const held = focusOf({ ...EMPTY_STATE, only: ["layering"] }, links, ledgerMap.findings, bypassed, upward)!;
    expect([...held.parts].sort()).toEqual(["api", "ledger-store"]);
    expect([...held.edges]).toEqual([lineKey("ledger-store", "api")]);
  });
});

describe("reach", () => {
  it("stops at a loop", () => {
    expect([...reach([{ from: "a", to: "b" }, { from: "b", to: "a" }], "a", "down")]).toEqual(["a", "b"]);
  });
});

describe("callsOf", () => {
  it("lists calls out and in, most references first", () => {
    expect(callsOf(links, "api", "out").map((call) => call.id)).toEqual(["ledger-core", "payments"]);
    expect(callsOf(links, "api", "in").map((call) => [call.id, call.references])).toEqual([["web", 40], ["mobile", 31], ["cli", 12]]);
  });
});

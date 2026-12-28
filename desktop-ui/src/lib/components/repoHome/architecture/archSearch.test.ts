import { describe, expect, it } from "bun:test";
import { marked, matches, searchParts } from "./archSearch";

const items = [
  { id: "web", label: "Web app" },
  { id: "ledger-core", label: "ledger-core" },
  { id: "ledger-store", label: "ledger-store" },
  { id: "x-svc-stripe", label: "Stripe" },
  { id: "api", label: "API service" },
];

describe("searchParts", () => {
  it("finds by label or id, case aside, prefixes first", () => {
    expect(searchParts(items, "LEDGER").map((hit) => hit.id)).toEqual(["ledger-core", "ledger-store"]);
    expect(searchParts(items, "svc").map((hit) => [hit.id, hit.field])).toEqual([["x-svc-stripe", "id"]]);
    expect(searchParts(items, "s")[0].id).toBe("x-svc-stripe");
  });

  it("is empty for a blank query and capped", () => {
    expect(searchParts(items, "  ")).toEqual([]);
    expect(searchParts(items, "e", 2)).toHaveLength(2);
  });

  it("tells whether a part matches", () => {
    expect(matches(items[0], "web")).toBe(true);
    expect(matches(items[0], "")).toBe(false);
  });

  it("marks the match in a label", () => {
    expect(marked("Web app", "APP")).toEqual({ before: "Web ", match: "app", after: "" });
    expect(marked("Web app", "zzz")).toEqual({ before: "Web app", match: "", after: "" });
  });
});

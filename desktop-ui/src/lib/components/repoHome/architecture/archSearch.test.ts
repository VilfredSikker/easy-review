import { describe, expect, it } from "bun:test";
import { fileQuery, marked, matches, searchOptions, searchParts } from "./archSearch";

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

describe("searchOptions", () => {
  const parts = [
    { id: "payments", label: "payments", paths: ["src/payments/**", "src/payments-sdk/*.ts"] },
    { id: "api", label: "API service", paths: ["src/api/**"] },
  ];
  const files = [
    { path: "src/payments/refund.ts", part: "payments" },
    { path: "src/api/routes/pay.ts", part: "api" },
  ];

  it("groups parts, the paths parts cover, then files", () => {
    expect(searchOptions(parts, files, "pay").map((option) => [option.group, option.text])).toEqual([
      ["parts", "payments"],
      ["paths", "src/payments/**"],
      ["paths", "src/payments-sdk/*.ts"],
      ["files", "src/payments/refund.ts"],
      ["files", "src/api/routes/pay.ts"],
    ]);
  });

  it("drops file hits the query no longer matches and points each at its part", () => {
    const options = searchOptions(parts, files, "refund");
    expect(options.map((option) => [option.group, option.id])).toEqual([["files", "payments"]]);
    expect(searchOptions(parts, files, " ")).toEqual([]);
  });

  it("matches a part by a path it covers", () => {
    expect(matches(parts[1], "src/api")).toBe(true);
  });

  it("asks for files only once the query is long enough", () => {
    expect([fileQuery(""), fileQuery("a"), fileQuery(" ab ")]).toEqual([null, null, "ab"]);
  });
});

import { describe, expect, test } from "bun:test";
import { asErError, isNotFound } from "./client";

describe("isNotFound", () => {
  test("is true for a not_found command error", () => {
    expect(isNotFound({ kind: "not_found", message: "no open tab has that key" })).toBe(true);
  });

  test("is false for any other kind", () => {
    expect(isNotFound({ kind: "internal", message: "boom" })).toBe(false);
    expect(isNotFound({ kind: "refused", message: "no" })).toBe(false);
  });

  test("is false for a rejection that is not a command error", () => {
    expect(isNotFound(new Error("not_found"))).toBe(false);
    expect(isNotFound("not_found")).toBe(false);
    expect(isNotFound(null)).toBe(false);
  });

  test("agrees with asErError on the kind", () => {
    expect(asErError({ kind: "not_found", message: "x" }).kind).toBe("not_found");
  });
});

describe("asErError", () => {
  test("keeps the arena cost refusal's own kind", () => {
    expect(asErError({ kind: "cost_limit", message: "over" })).toEqual({ kind: "cost_limit", message: "over" });
  });
});

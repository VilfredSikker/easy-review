import { describe, expect, it } from "bun:test";
import { stringField } from "./browserPayload";

describe("browserPayload field readers", () => {
  it("keeps strings and drops everything else", () => {
    expect(stringField({ a: "x", b: 1 }, "a")).toBe("x");
    expect(stringField({ a: "x", b: 1 }, "b")).toBeNull();
    expect(stringField({}, "a")).toBeNull();
  });
});

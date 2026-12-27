import { describe, expect, it } from "bun:test";
import { asErError } from "$lib/protocol/client";

describe("ArenaLauncher", () => {
  it("finds the cost refusal in a plain ErError object", () => {
    const refusal = { kind: "invalid", message: "estimated cost $40.00 exceeds limit $25.00; pass confirm=true" };
    expect(String(refusal)).toBe("[object Object]");
    expect(asErError(refusal).message).toContain("exceeds limit");
  });
});

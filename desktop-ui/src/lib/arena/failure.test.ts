import { describe, expect, it } from "bun:test";
import { arenaFailure, isCostRefusal } from "./failure";

describe("arenaFailure", () => {
  it("keeps the ErError it wraps, so a cost refusal is recognised by its kind", () => {
    const failure = arenaFailure({ kind: "cost_limit", message: "estimated cost $31.00 exceeds limit $25.00" });

    expect(failure).toBeInstanceOf(Error);
    expect(failure.message).toBe("estimated cost $31.00 exceeds limit $25.00");
    expect(isCostRefusal(failure)).toBe(true);
    expect(isCostRefusal({ kind: "cost_limit", message: "over" })).toBe(true);
  });

  it("does not read a refusal's text as a cost refusal", () => {
    const worded = arenaFailure({ kind: "refused", message: "estimated cost $31.00 exceeds limit $25.00" });
    const other = arenaFailure({ kind: "refused", message: "No tab is open" });

    expect(isCostRefusal(worded)).toBe(false);
    expect(other.message).toBe("No tab is open");
    expect(isCostRefusal(other)).toBe(false);
    expect(isCostRefusal(new Error("exceeds limit"))).toBe(false);
  });
});

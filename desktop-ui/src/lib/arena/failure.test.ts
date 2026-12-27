import { describe, expect, it } from "bun:test";
import { arenaFailure, isCostRefusal } from "./failure";

describe("arenaFailure", () => {
  it("carries the text of a plain ErError object, so a cost refusal is recognised", () => {
    const failure = arenaFailure({ kind: "refused", message: "estimated cost $31.00 exceeds limit $25.00" });

    expect(failure).toBeInstanceOf(Error);
    expect(failure.message).toBe("estimated cost $31.00 exceeds limit $25.00");
    expect(isCostRefusal(failure)).toBe(true);
  });

  it("leaves any other refusal to the store's toast", () => {
    const failure = arenaFailure({ kind: "refused", message: "No tab is open" });

    expect(failure.message).toBe("No tab is open");
    expect(isCostRefusal(failure)).toBe(false);
  });
});

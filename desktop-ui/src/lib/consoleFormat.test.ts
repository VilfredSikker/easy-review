import { describe, expect, it } from "bun:test";
import { formatConsoleArgs } from "./consoleFormat";

describe("formatConsoleArgs", () => {
  it("writes a thrown error as its message, not an empty object", () => {
    const error = new Error("GitHub rate limit reached, try again in about a minute.", {
      cause: { kind: "refused" },
    });
    expect(formatConsoleArgs(["open_pr_review failed:", error])).toBe(
      "open_pr_review failed: GitHub rate limit reached, try again in about a minute.",
    );
  });

  it("writes other values as JSON", () => {
    expect(formatConsoleArgs(["x", { kind: "refused", message: "no" }, 3])).toBe(
      'x {"kind":"refused","message":"no"} 3',
    );
  });

  it("writes a value JSON cannot hold as text", () => {
    const cyclic: { self?: unknown } = {};
    cyclic.self = cyclic;
    expect(formatConsoleArgs([undefined, cyclic])).toBe("undefined [object Object]");
  });
});

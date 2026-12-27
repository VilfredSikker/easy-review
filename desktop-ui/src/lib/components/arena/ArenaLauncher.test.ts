import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { asErError } from "$lib/protocol/client";

describe("ArenaLauncher", () => {
  it("reads the cost refusal's kind from a plain ErError object", () => {
    const refusal = { kind: "cost_limit", message: "estimated cost $40.00 exceeds limit $25.00; pass confirm=true" };
    expect(String(refusal)).toBe("[object Object]");
    expect(asErError(refusal).kind).toBe("cost_limit");
  });

  it("matches the cost refusal by kind, not by its text", () => {
    const src = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "ArenaLauncher.svelte"), "utf8");
    expect(src).toContain("if (isCostRefusal(e))");
    expect(src).not.toContain('includes("exceeds limit")');
  });
});

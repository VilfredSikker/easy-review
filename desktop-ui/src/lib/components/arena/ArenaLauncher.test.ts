import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { asErError } from "$lib/protocol/client";

const src = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "ArenaLauncher.svelte"), "utf8");

describe("ArenaLauncher", () => {
  it("resets its form only when it opens, not when the preset or picks move while open", () => {
    expect(src).toContain('import { untrack } from "svelte";');
    expect(src).toContain("if (!open) return;\n    untrack(resetForOpen);");
    const reset = src.slice(src.indexOf("function resetForOpen()"), src.indexOf("untrack(resetForOpen)"));
    expect(reset).toContain("selectedPaths = [];");
    expect(reset).toContain("picks = new Set(preset");
  });

  it("reads a refusal's text from the ErError the client throws", () => {
    expect(src).not.toContain("e instanceof Error ? e.message : String(e)");
    expect(src).not.toContain('app.showToast("error", String(e))');
    expect(src).toContain("estimateError = asErError(e).message;");
    expect(src).toContain("const msg = asErError(e).message;\n      if (msg.includes(\"exceeds limit\"))");
  });

  it("finds the cost refusal in a plain ErError object", () => {
    const refusal = { kind: "invalid", message: "estimated cost $40.00 exceeds limit $25.00; pass confirm=true" };
    expect(String(refusal)).toBe("[object Object]");
    expect(asErError(refusal).message).toContain("exceeds limit");
  });
});

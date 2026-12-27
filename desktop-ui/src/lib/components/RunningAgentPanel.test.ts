import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const src = readFileSync(join(dirname(fileURLToPath(import.meta.url)), "RunningAgentPanel.svelte"), "utf8");

describe("RunningAgentPanel log", () => {
  it("is filled only by the log it follows, so a jobs push cannot blank it", () => {
    expect(src).not.toContain("recent_log");
    expect(src).toContain("const logLines = $derived(read.taskId === taskId ? read.lines : []);");
  });
});

import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";

const src = readFileSync(new URL("./commandPaletteMenus.ts", import.meta.url), "utf8");

describe("palette performance log command", () => {
  it("registers a Toggle performance log action that toggles the __erPerf hook", () => {
    expect(src).toContain('id: "toggle-perf-log"');
    expect(src).toContain('label: "Toggle performance log"');
    expect(src).toContain("togglePerfLog(windowPerfHook())");
  });
});

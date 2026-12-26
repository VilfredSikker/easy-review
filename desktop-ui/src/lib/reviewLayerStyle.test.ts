import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { HIDDEN_LAYER_STYLE, hiddenLayerStyle } from "./reviewLayerStyle";

const here = dirname(fileURLToPath(import.meta.url));
const layout = readFileSync(join(here, "..", "routes", "pr", "[tab]", "(review)", "+layout.svelte"), "utf8");

describe("hidden review list", () => {
  it("skips layout and paint of the hidden list and keeps visibility as the fallback", () => {
    expect(hiddenLayerStyle(true)).toBe(HIDDEN_LAYER_STYLE);
    expect(HIDDEN_LAYER_STYLE).toContain("content-visibility:hidden");
    expect(HIDDEN_LAYER_STYLE).toContain("visibility:hidden");
    expect(hiddenLayerStyle(false)).toBeUndefined();
  });

  it("is what the review layout hides the list not shown with", () => {
    expect(layout.match(/style=\{hiddenLayerStyle\(hidden\)\}/g)?.length).toBe(1);
  });
});

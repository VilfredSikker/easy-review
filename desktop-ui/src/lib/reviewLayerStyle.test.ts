import { describe, expect, it } from "bun:test";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { HIDDEN_LAYER_STYLE, hiddenLayerStyle, tourTreeStyle } from "./reviewLayerStyle";

const here = dirname(fileURLToPath(import.meta.url));
const app = readFileSync(join(here, "components", "shell", "ReviewArea.svelte"), "utf8");
const layout = readFileSync(join(here, "components", "shell", "RightPanelHost.svelte"), "utf8");

describe("hidden review layer", () => {
  it("skips layout and paint of the hidden layer and keeps visibility as the fallback", () => {
    expect(hiddenLayerStyle(true)).toBe(HIDDEN_LAYER_STYLE);
    expect(HIDDEN_LAYER_STYLE).toContain("content-visibility:hidden");
    expect(HIDDEN_LAYER_STYLE).toContain("visibility:hidden");
    expect(hiddenLayerStyle(false)).toBeUndefined();
  });

  it("is what the diff layer under the Overview page uses", () => {
    expect(app).not.toContain("class:invisible={hidden}");
    expect(app.match(/style=\{hiddenLayerStyle\(hidden\)\}/g)?.length).toBe(1);
  });
});

describe("file tree under the Tour", () => {
  it("hides the tree instead of taking its box away", () => {
    expect(tourTreeStyle(true)).toBe("display:none");
    expect(tourTreeStyle(false)).toBe("display:contents");
  });

  it("keeps the tree mounted across Tour and Diff", () => {
    expect(app).not.toContain("{#if !inTour}");
    const tree = app.indexOf("<FileTree");
    const wrapper = app.lastIndexOf("tourTreeStyle(inTour)", tree);
    expect(wrapper).toBeGreaterThan(-1);
    expect(app.lastIndexOf("{#if tourMissing}", tree)).toBe(-1);
  });

  it("hides the tree and takes it out of focus whenever the mode is Tour, empty tour included", () => {
    expect(app).toContain(
      '<div style={tourTreeStyle(inTour)} inert={inTour} data-testid="tree-slot">',
    );
    expect(app).toContain("const tourMissing = $derived(inTour && ");
  });

  it("keys the right panel on an identity that ignores the Tour", () => {
    expect(layout).toContain("{#key pageView.current ? rightPanelIdentity(pageView.current) : \"none\"}");
    expect(layout).not.toContain("viewIdentity(pageView.current)");
  });
});

import { describe, expect, it } from "bun:test";
import { tooltipPosition } from "./tooltipPosition";

const viewport = { width: 800, height: 600 };

describe("tooltipPosition", () => {
  it("sits below the host, aligned to its left edge", () => {
    expect(tooltipPosition({ left: 100, top: 40, bottom: 70 }, { width: 200, height: 30 }, viewport)).toEqual({
      left: 100,
      top: 76,
    });
  });

  it("is pulled back inside the right edge", () => {
    expect(tooltipPosition({ left: 700, top: 40, bottom: 70 }, { width: 360, height: 30 }, viewport).left).toBe(432);
  });

  it("never passes the left edge, even when wider than the viewport", () => {
    expect(tooltipPosition({ left: 2, top: 40, bottom: 70 }, { width: 900, height: 30 }, viewport).left).toBe(8);
  });

  it("flips above the host when it would pass the bottom edge", () => {
    expect(tooltipPosition({ left: 100, top: 560, bottom: 590 }, { width: 200, height: 30 }, viewport).top).toBe(524);
  });
});

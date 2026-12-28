import { describe, expect, it } from "bun:test";
import {
  bringIntoView,
  cameraTransform,
  centreAt,
  fitCamera,
  fitKey,
  FIT_MAX,
  IDENTITY,
  MAX_ZOOM,
  MIN_ZOOM,
  minimap,
  minimapToWorld,
  panBy,
  wheelFactor,
  zoomAt,
  zoomPercent,
  zoomStep,
} from "./mapCamera";

const map = { x: 0, y: -20, width: 1000, height: 500 };
const view = { width: 800, height: 600 };

describe("fitCamera", () => {
  it("fits the whole map inside the view and centres it", () => {
    const camera = fitCamera(map, view);
    expect(camera.k).toBeCloseTo((800 - 30) / 1000);
    const left = camera.x + map.x * camera.k;
    const right = camera.x + (map.x + map.width) * camera.k;
    expect(left).toBeCloseTo(800 - right);
    const top = camera.y + map.y * camera.k;
    const bottom = camera.y + (map.y + map.height) * camera.k;
    expect(top).toBeCloseTo(600 - bottom);
  });

  it("never blows a small map up past the fit limit, and leaves room for a panel", () => {
    expect(fitCamera({ x: 0, y: 0, width: 100, height: 50 }, view).k).toBe(FIT_MAX);
    const reserved = fitCamera(map, view, 300);
    expect(reserved.x + (map.x + map.width) * reserved.k).toBeLessThanOrEqual(500);
  });

  it("keeps the map below a reserved strip at the top", () => {
    const reserved = fitCamera(map, view, 0, 60);
    expect(reserved.y + map.y * reserved.k).toBeGreaterThanOrEqual(60);
    expect(reserved.y + (map.y + map.height) * reserved.k).toBeLessThanOrEqual(600);
    expect(reserved.k).toBeLessThanOrEqual(fitCamera(map, view).k);
  });

  it("still contains a map too big for the zoom floor, and lets the zoom go down to that fit", () => {
    const tall = { x: 0, y: 0, width: 1098, height: 2110 };
    const canvas = { width: 1072, height: 525 };
    expect(tall.height * MIN_ZOOM).toBeGreaterThan(canvas.height);
    const camera = fitCamera(tall, canvas);
    expect(camera.k).toBeLessThan(MIN_ZOOM);
    expect(camera.y + tall.y * camera.k).toBeGreaterThanOrEqual(0);
    expect(camera.y + (tall.y + tall.height) * camera.k).toBeLessThanOrEqual(canvas.height);
    expect(camera.x + tall.x * camera.k).toBeGreaterThanOrEqual(0);
    expect(camera.x + (tall.x + tall.width) * camera.k).toBeLessThanOrEqual(canvas.width);
    expect(minimap(tall, camera, canvas).whole).toBe(true);
    expect(zoomStep(camera, canvas, -1, camera.k).k).toBeCloseTo(camera.k);
    expect(zoomStep(zoomStep(camera, canvas, 2, camera.k), canvas, -4, camera.k).k).toBeCloseTo(camera.k);
    expect(zoomAt(IDENTITY, { x: 0, y: 0 }, 0.001, 0.5).k).toBe(MIN_ZOOM);
  });

  it("stays put before the view has a size", () => {
    expect(fitCamera(map, { width: 0, height: 0 })).toEqual(IDENTITY);
    expect(fitCamera({ x: 0, y: 0, width: 0, height: 0 }, view)).toEqual(IDENTITY);
  });
});

describe("fitKey", () => {
  const on = { lens: "map", open: null, hide: ["Storage", "Edge"], full: false };

  it("refits when the map lens, the opened part, the hidden layers or full screen change", () => {
    const base = fitKey(on, map);
    for (const changed of [{ lens: "pr" }, { open: "ledger-core" }, { hide: ["Storage"] }, { full: true }]) {
      expect(fitKey({ ...on, ...changed }, map)).not.toBe(base);
    }
    expect(fitKey(on, { ...map, width: 1200 })).not.toBe(base);
  });

  it("keeps the camera when only the order of the hidden layers changes", () => {
    expect(fitKey({ ...on, hide: ["Edge", "Storage"] }, map)).toBe(fitKey(on, map));
  });
});

describe("zoom and pan", () => {
  it("zooms about the pointer, so the point under it stays put", () => {
    const start = { k: 1, x: 10, y: 20 };
    const point = { x: 300, y: 200 };
    const world = { x: (point.x - start.x) / start.k, y: (point.y - start.y) / start.k };
    const next = zoomAt(start, point, 2);
    expect(next.k).toBe(2);
    expect(next.x + world.x * next.k).toBeCloseTo(point.x);
    expect(next.y + world.y * next.k).toBeCloseTo(point.y);
  });

  it("clamps the zoom", () => {
    expect(zoomAt(IDENTITY, { x: 0, y: 0 }, 100).k).toBe(MAX_ZOOM);
    expect(zoomAt(IDENTITY, { x: 0, y: 0 }, 0.001).k).toBe(MIN_ZOOM);
  });

  it("steps the zoom about the centre of the view, and reads it as a percent", () => {
    const next = zoomStep(IDENTITY, view, 1);
    expect(next.k).toBe(1.25);
    expect(zoomPercent(next)).toBe("125%");
    expect(zoomStep(next, view, -1).k).toBeCloseTo(1);
  });

  it("turns the wheel into a factor, lines included", () => {
    expect(wheelFactor(0)).toBe(1);
    expect(wheelFactor(-100)).toBeGreaterThan(1);
    expect(wheelFactor(100)).toBeLessThan(1);
    expect(wheelFactor(3, 1)).toBeCloseTo(wheelFactor(48));
  });

  it("pans, centres and brings a tile into view only when it is off screen", () => {
    expect(panBy(IDENTITY, 5, -5)).toEqual({ k: 1, x: 5, y: -5 });
    expect(centreAt({ k: 2, x: 0, y: 0 }, { x: 100, y: 50 }, view)).toEqual({ k: 2, x: 200, y: 200 });
    const shown = { x: 100, y: 100, width: 50, height: 20 };
    expect(bringIntoView(IDENTITY, shown, view)).toBe(IDENTITY);
    const far = bringIntoView(IDENTITY, { x: 2000, y: 100, width: 50, height: 20 }, view);
    expect(far.x + 2025).toBe(400);
  });

  it("writes the SVG transform", () => {
    expect(cameraTransform({ k: 0.5, x: 3, y: 4 })).toBe("translate(3 4) scale(0.5)");
  });
});

describe("minimap", () => {
  it("is not needed while the whole map is in view", () => {
    expect(minimap(map, fitCamera(map, view), view).whole).toBe(true);
    expect(minimap(map, zoomStep(fitCamera(map, view), view, 3), view).whole).toBe(false);
  });

  it("draws the view as a box, and maps a click back to the map", () => {
    const camera = { k: 2, x: -400, y: -200 };
    const mini = minimap(map, camera, view);
    expect(mini.view.width).toBeCloseTo((800 / 2) * mini.scale);
    const world = minimapToWorld(mini, { x: mini.view.x, y: mini.view.y });
    expect(world.x).toBeCloseTo(200);
    expect(world.y).toBeCloseTo(100);
  });
});

import type { Bounds, Point } from "./archRoute";

export interface Camera {
  k: number;
  x: number;
  y: number;
}

export interface Size {
  width: number;
  height: number;
}

export interface Minimap {
  scale: number;
  ox: number;
  oy: number;
  view: Bounds;
  whole: boolean;
}

export const MIN_ZOOM = 0.25;
export const MAX_ZOOM = 3;
export const FIT_MAX = 1.15;
export const FIT_PAD = 30;
export const ZOOM_STEP = 1.25;
export const MINI: Size = { width: 170, height: 108 };
const MINI_FILL = 0.92;
const WHEEL_RATE = 0.0015;
const EDGE_SLACK = 2;
const IN_VIEW_MARGIN = 40;

export interface FitOn {
  lens: string;
  open: string | null;
  hide: readonly string[];
  full: boolean;
}

export function fitKey(on: FitOn, bounds: Bounds): string {
  return [on.lens, on.open ?? "", [...on.hide].sort().join(","), on.full ? "full" : "", bounds.x, bounds.y, bounds.width, bounds.height].join("\u0000");
}

export const IDENTITY: Camera = { k: 1, x: 0, y: 0 };

const clampZoom = (k: number, floor: number) => Math.max(Math.min(MIN_ZOOM, floor), Math.min(MAX_ZOOM, k));

export function fitCamera(bounds: Bounds, view: Size, reserveRight = 0, reserveTop = 0): Camera {
  const width = view.width - reserveRight;
  const height = view.height - reserveTop;
  if (width <= FIT_PAD || height <= FIT_PAD || bounds.width <= 0 || bounds.height <= 0) return IDENTITY;
  const k = Math.min(FIT_MAX, (width - FIT_PAD) / bounds.width, (height - FIT_PAD) / bounds.height);
  return { k, x: (width - bounds.width * k) / 2 - bounds.x * k, y: reserveTop + (height - bounds.height * k) / 2 - bounds.y * k };
}

export function zoomAt(camera: Camera, point: Point, factor: number, floor = MIN_ZOOM): Camera {
  const k = clampZoom(camera.k * factor, floor);
  const ratio = k / camera.k;
  return { k, x: point.x - (point.x - camera.x) * ratio, y: point.y - (point.y - camera.y) * ratio };
}

export function zoomStep(camera: Camera, view: Size, steps: number, floor = MIN_ZOOM): Camera {
  return zoomAt(camera, { x: view.width / 2, y: view.height / 2 }, ZOOM_STEP ** steps, floor);
}

export function wheelFactor(deltaY: number, deltaMode = 0): number {
  const pixels = deltaMode === 1 ? deltaY * 16 : deltaY;
  return Math.exp(-pixels * WHEEL_RATE);
}

export function panBy(camera: Camera, dx: number, dy: number): Camera {
  return { ...camera, x: camera.x + dx, y: camera.y + dy };
}

export function centreAt(camera: Camera, world: Point, view: Size): Camera {
  return { ...camera, x: view.width / 2 - world.x * camera.k, y: view.height / 2 - world.y * camera.k };
}

export function bringIntoView(camera: Camera, rect: Bounds, view: Size): Camera {
  const centre = { x: rect.x + rect.width / 2, y: rect.y + rect.height / 2 };
  const sx = camera.x + centre.x * camera.k;
  const sy = camera.y + centre.y * camera.k;
  const shown = sx > IN_VIEW_MARGIN && sx < view.width - IN_VIEW_MARGIN && sy > IN_VIEW_MARGIN && sy < view.height - IN_VIEW_MARGIN;
  return shown ? camera : centreAt(camera, centre, view);
}

export function cameraTransform(camera: Camera): string {
  return `translate(${camera.x} ${camera.y}) scale(${camera.k})`;
}

export function zoomPercent(camera: Camera): string {
  return `${Math.round(camera.k * 100)}%`;
}

export function minimap(bounds: Bounds, camera: Camera, view: Size, size: Size = MINI): Minimap {
  const scale = bounds.width > 0 && bounds.height > 0 ? Math.min(size.width / bounds.width, size.height / bounds.height) * MINI_FILL : 1;
  const ox = (size.width - bounds.width * scale) / 2 - bounds.x * scale;
  const oy = (size.height - bounds.height * scale) / 2 - bounds.y * scale;
  const shown: Bounds = { x: -camera.x / camera.k, y: -camera.y / camera.k, width: view.width / camera.k, height: view.height / camera.k };
  const whole =
    shown.x <= bounds.x + EDGE_SLACK &&
    shown.y <= bounds.y + EDGE_SLACK &&
    shown.x + shown.width >= bounds.x + bounds.width - EDGE_SLACK &&
    shown.y + shown.height >= bounds.y + bounds.height - EDGE_SLACK;
  return { scale, ox, oy, view: { x: ox + shown.x * scale, y: oy + shown.y * scale, width: shown.width * scale, height: shown.height * scale }, whole };
}

export function minimapToWorld(mini: Minimap, point: Point): Point {
  return { x: (point.x - mini.ox) / mini.scale, y: (point.y - mini.oy) / mini.scale };
}

import type { AppTheme } from "./themes";

export type DiffBgKind = "add" | "del" | "context";

export function diffBgKind(kind: string): DiffBgKind {
  return kind === "add" || kind === "del" ? kind : "context";
}

const TARGET_CONTRAST = 4.5;

const DARKEN_ABOVE = 0.179;

type Rgb = [number, number, number];

function parseHex(hex: string): Rgb | null {
  if (!hex || hex[0] !== "#") return null;
  let h = hex.slice(1);
  if (h.length === 3) h = h[0] + h[0] + h[1] + h[1] + h[2] + h[2];
  if (h.length === 8) h = h.slice(0, 6);
  if (h.length !== 6) return null;
  const n = parseInt(h, 16);
  if (Number.isNaN(n)) return null;
  return [(n >> 16) & 0xff, (n >> 8) & 0xff, n & 0xff];
}

function toHex([r, g, b]: Rgb): string {
  const c = (v: number) =>
    Math.round(Math.max(0, Math.min(255, v)))
      .toString(16)
      .padStart(2, "0");
  return `#${c(r)}${c(g)}${c(b)}`;
}

function channelLin(v: number): number {
  const s = v / 255;
  return s <= 0.03928 ? s / 12.92 : Math.pow((s + 0.055) / 1.055, 2.4);
}

function relLuminance([r, g, b]: Rgb): number {
  return 0.2126 * channelLin(r) + 0.7152 * channelLin(g) + 0.0722 * channelLin(b);
}

function contrast(a: Rgb, b: Rgb): number {
  const la = relLuminance(a);
  const lb = relLuminance(b);
  const hi = Math.max(la, lb);
  const lo = Math.min(la, lb);
  return (hi + 0.05) / (lo + 0.05);
}

export function contrastRatio(a: string, b: string): number {
  const ra = parseHex(a);
  const rb = parseHex(b);
  if (!ra || !rb) return 1;
  return contrast(ra, rb);
}

function nudgeToContrast(fg: Rgb, bg: Rgb, target: number): Rgb {
  if (contrast(fg, bg) >= target) return fg;
  const darken = relLuminance(bg) >= DARKEN_ABOVE;
  const blendAsEmitted = (t: number): Rgb =>
    darken
      ? [Math.round(fg[0] * (1 - t)), Math.round(fg[1] * (1 - t)), Math.round(fg[2] * (1 - t))]
      : [
          Math.round(fg[0] + (255 - fg[0]) * t),
          Math.round(fg[1] + (255 - fg[1]) * t),
          Math.round(fg[2] + (255 - fg[2]) * t),
        ];

  let lo = 0;
  let hi = 1;
  let best = darken ? ([0, 0, 0] as Rgb) : ([255, 255, 255] as Rgb);
  for (let i = 0; i < 22; i++) {
    const t = (lo + hi) / 2;
    const cand = blendAsEmitted(t);
    if (contrast(cand, bg) >= target) {
      best = cand;
      hi = t;
    } else {
      lo = t;
    }
  }
  return best;
}

function backgroundFor(theme: AppTheme, kind: DiffBgKind, changed: boolean): string | null {
  if (kind === "add") return changed ? theme.addChangedBg : theme.addBg;
  if (kind === "del") return changed ? theme.delChangedBg : theme.delBg;
  return null;
}

const cache = new Map<string, string>();

// ADR 0176
export function correctSyntaxColor(
  color: string | undefined,
  theme: AppTheme,
  kind: DiffBgKind,
  changed: boolean,
): string | undefined {
  if (!color) return color;
  const bgHex = backgroundFor(theme, kind, changed);
  if (!bgHex) return color;

  const key = `${color}|${theme.name}|${kind}|${changed ? 1 : 0}`;
  const hit = cache.get(key);
  if (hit !== undefined) return hit;

  const fg = parseHex(color);
  const bg = parseHex(bgHex);
  const out = fg && bg ? toHex(nudgeToContrast(fg, bg, TARGET_CONTRAST)) : color;
  cache.set(key, out);
  return out;
}

export const MIN_DIFF_CONTRAST = TARGET_CONTRAST;

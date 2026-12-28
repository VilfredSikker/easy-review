import type { ArchCompare } from "$lib/protocol/generated/ArchCompare";
import type { ArchFindingKind } from "$lib/protocol/generated/ArchFindingKind";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
import type { Freshness } from "$lib/protocol/generated/Freshness";
import type { PillTone } from "$lib/pillTone";
import { outsideLabel, type TileModel } from "./archLayout";

export interface Badge {
  text: string;
  short: string;
  tone: PillTone;
}

export interface Overlays {
  overlay: ArchOverlay | null;
  docs: boolean;
  compare: ArchCompare | null;
}

const FRESHNESS: Readonly<Record<Freshness, Badge>> = {
  current: { text: "doc current", short: "doc current", tone: "success" },
  aging: { text: "doc aging", short: "doc aging", tone: "warning" },
  out_of_date: { text: "doc out of date", short: "doc out of date", tone: "risk-high" },
  unknown: { text: "doc freshness unknown", short: "doc unknown", tone: "neutral" },
};

const NO_DOC: Badge = { text: "no doc", short: "no doc", tone: "neutral" };

const FINDING_TITLE: Readonly<Record<ArchFindingKind, string>> = {
  layering: "Layering",
  central_part: "Central part",
  port_bypass: "Port bypass",
  unreferenced_folder: "Unreferenced folder",
};

export function findingTitle(kind: ArchFindingKind, checkFirst: boolean): string {
  if (kind === "unreferenced_folder" && checkFirst) return "Unreferenced folder, check first";
  return FINDING_TITLE[kind];
}

export function filesText(files: number): string {
  return files === 1 ? "1 file" : `${files} files`;
}

function overlayBadges(tile: TileModel, overlay: ArchOverlay | null): Badge[] {
  if (!overlay?.available) return [];
  if (overlay.touched.includes(tile.id)) {
    const text = `changed in PR #${overlay.pr}`;
    return [{ text, short: text, tone: "risk-med" }];
  }
  if (overlay.importing.includes(tile.id)) return [{ text: "imports a changed part", short: "imports a change", tone: "info" }];
  return [];
}

function compareBadges(tile: TileModel, compare: ArchCompare | null): Badge[] {
  if (!compare || compare.extracting || compare.error) return [];
  if (compare.partsAdded.includes(tile.id)) return [{ text: `new since ${compare.otherRef}`, short: "new part", tone: "info" }];
  const moved = compare.layerMoves.find((move) => move.part === tile.id);
  return moved ? [{ text: `was ${moved.from} in ${compare.otherRef}`, short: `was ${moved.from}`, tone: "warning" }] : [];
}

export function tileBadges(tile: TileModel, overlays: Overlays): Badge[] {
  if (tile.outside) return [];
  const badges = [...overlayBadges(tile, overlays.overlay), ...compareBadges(tile, overlays.compare)];
  if (overlays.docs) badges.push(tile.freshness ? FRESHNESS[tile.freshness] : NO_DOC);
  return badges;
}

export interface MetaRow {
  text: string;
  tone: PillTone | null;
}

export interface TileMeta {
  rows: MetaRow[];
  title: string;
}

export function tileMeta(tile: TileModel, overlays: Overlays): TileMeta {
  if (tile.outside) return { rows: [{ text: "outside system", tone: null }], title: "outside system" };
  const badges = tileBadges(tile, overlays);
  if (badges.length > 0) {
    return { rows: badges.map((badge) => ({ text: badge.short, tone: badge.tone })), title: badges.map((badge) => badge.text).join(", ") };
  }
  const files = tile.files === null ? "" : filesText(tile.files);
  return { rows: files ? [{ text: files, tone: null }] : [], title: files };
}

export function metaRowCount(overlays: Overlays): number {
  const overlay = overlays.overlay?.available ? 1 : 0;
  const compare = overlays.compare && !overlays.compare.extracting && !overlays.compare.error ? 1 : 0;
  return Math.max(1, overlay + compare + (overlays.docs ? 1 : 0));
}

export function clipText(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, Math.max(1, max - 1))}…` : text;
}

export function tileTone(tile: TileModel, overlay: ArchOverlay | null): "changed" | "importing" | "plain" {
  if (!overlay?.available) return "plain";
  if (overlay.touched.includes(tile.id)) return "changed";
  return overlay.importing.includes(tile.id) ? "importing" : "plain";
}

export function mapStatus(map: ArchMap): string {
  if (map.extracting) return "Extracting the map…";
  if (map.commit) return `Map extracted at ${map.commit.slice(0, 7)} · no agent involved`;
  return "No map extracted yet";
}

export function runtimeHint(map: ArchMap): string | null {
  return map.runtime === "missing" ? "er Map runs on node 18 or later, or bun. Install one and put it on your PATH, then extract again." : null;
}

export function labelsOf(ids: readonly string[], map: Pick<ArchMap, "parts">): string[] {
  return ids.map((id) => map.parts.find((part) => part.id === id)?.label || id);
}

export function joinNames(names: readonly string[]): string {
  if (names.length <= 1) return names[0] ?? "";
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

export function overlayNote(overlay: ArchOverlay | null): string | null {
  if (!overlay) return null;
  if (!overlay.available) return overlay.unavailableReason ?? `PR #${overlay.pr} is not available here. Open the PR to fetch it.`;
  if (overlay.extracting) return `Extracting PR #${overlay.pr}…`;
  return overlay.error;
}

export function compareNote(compare: ArchCompare | null, release: string, asked: boolean): string | null {
  if (!compare) return asked ? `Extracting ${release}…` : null;
  if (compare.extracting) return `Extracting ${compare.otherRef}…`;
  return compare.error;
}

export const FINDING_CHIP: Readonly<Record<ArchFindingKind, string>> = {
  port_bypass: "Skips a port",
  layering: "Goes up a layer",
  central_part: "Central part",
  unreferenced_folder: "Unreferenced folder",
};

export const FINDING_TONE: Readonly<Record<ArchFindingKind, "error" | "warning" | "info">> = {
  port_bypass: "error",
  layering: "info",
  central_part: "info",
  unreferenced_folder: "warning",
};

export function referencesText(count: number): string {
  return count === 1 ? "1 reference" : `${count} references`;
}

export function partsText(count: number): string {
  return count === 1 ? "1 part" : `${count} parts`;
}

export function nameOf(id: string, map: Pick<ArchMap, "parts">): string {
  const part = map.parts.find((held) => held.id === id);
  return part ? part.label || id : outsideLabel(id);
}

export const FRESHNESS_PILL: Readonly<Record<Freshness, { text: string; tone: PillTone }>> = {
  current: { text: "current", tone: "success" },
  aging: { text: "aging", tone: "warning" },
  out_of_date: { text: "out of date", tone: "risk-high" },
  unknown: { text: "unknown", tone: "neutral" },
};

export function reviewTold(overlay: ArchOverlay, map: Pick<ArchMap, "parts">): string | null {
  const touched = labelsOf(overlay.touched, map);
  if (touched.length === 0) return null;
  const importing = labelsOf(overlay.importing, map);
  const told = importing.length > 0 ? ` and is told that ${joinNames(importing)} import them` : "";
  return `PR #${overlay.pr} changes ${joinNames(touched)}. Its review reads their docs${told}.`;
}

export interface LegendItem {
  mark: "box" | "line" | "dash";
  color: string;
  text: string;
}

export function legendItems(lens: "map" | "pr" | "release" | "docs"): LegendItem[] {
  switch (lens) {
    case "pr":
      return [
        { mark: "box", color: "var(--color-emphasis)", text: "Changed by the PR" },
        { mark: "box", color: "color-mix(in srgb, var(--color-info) 45%, transparent)", text: "Imports a changed part" },
        { mark: "line", color: "var(--color-success)", text: "New call" },
        { mark: "dash", color: "var(--color-error)", text: "Skips a declared port" },
      ];
    case "release":
      return [
        { mark: "box", color: "var(--color-info)", text: "New since the release" },
        { mark: "box", color: "var(--color-warning)", text: "Moved layer" },
        { mark: "dash", color: "var(--color-error)", text: "Skips a declared port" },
      ];
    case "docs":
      return [
        { mark: "box", color: "var(--color-success)", text: "Doc current" },
        { mark: "box", color: "var(--color-warning)", text: "Doc aging" },
        { mark: "box", color: "var(--color-risk-high)", text: "Doc out of date" },
      ];
    default:
      return [
        { mark: "dash", color: "var(--color-error)", text: "Skips a declared port" },
        { mark: "line", color: "var(--color-muted)", text: "Calls, thicker for more references" },
      ];
  }
}

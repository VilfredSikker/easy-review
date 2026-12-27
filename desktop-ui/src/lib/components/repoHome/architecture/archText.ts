import type { ArchCompare } from "$lib/protocol/generated/ArchCompare";
import type { ArchFindingKind } from "$lib/protocol/generated/ArchFindingKind";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
import type { Freshness } from "$lib/protocol/generated/Freshness";
import type { PillTone } from "$lib/pillTone";
import type { TileModel } from "./archLayout";

export interface Badge {
  text: string;
  tone: PillTone;
}

export interface Overlays {
  overlay: ArchOverlay | null;
  docs: boolean;
  compare: ArchCompare | null;
}

const FRESHNESS: Readonly<Record<Freshness, Badge>> = {
  current: { text: "doc current", tone: "success" },
  aging: { text: "doc aging", tone: "warning" },
  out_of_date: { text: "doc out of date", tone: "risk-high" },
  unknown: { text: "doc freshness unknown", tone: "neutral" },
};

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
  if (overlay.touched.includes(tile.id)) return [{ text: `changed in PR #${overlay.pr}`, tone: "risk-med" }];
  if (overlay.importing.includes(tile.id)) return [{ text: "imports a changed part", tone: "info" }];
  return [];
}

function compareBadges(tile: TileModel, compare: ArchCompare | null): Badge[] {
  if (!compare || compare.extracting || compare.error) return [];
  if (compare.partsAdded.includes(tile.id)) return [{ text: `new since ${compare.otherRef}`, tone: "info" }];
  const moved = compare.layerMoves.find((move) => move.part === tile.id);
  return moved ? [{ text: `was ${moved.from} in ${compare.otherRef}`, tone: "warning" }] : [];
}

export function tileBadges(tile: TileModel, overlays: Overlays): Badge[] {
  if (tile.outside) return [];
  const badges = [...overlayBadges(tile, overlays.overlay), ...compareBadges(tile, overlays.compare)];
  if (overlays.docs) badges.push(tile.freshness ? FRESHNESS[tile.freshness] : { text: "no doc", tone: "neutral" });
  return badges;
}

export interface TileMeta {
  text: string;
  tone: PillTone | null;
}

export function tileMeta(tile: TileModel, overlays: Overlays): TileMeta {
  if (tile.outside) return { text: "outside system", tone: null };
  const badges = tileBadges(tile, overlays);
  if (badges.length > 0) return { text: badges.map((badge) => badge.text).join(" · "), tone: badges[0].tone };
  return { text: tile.files === null ? "" : filesText(tile.files), tone: null };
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

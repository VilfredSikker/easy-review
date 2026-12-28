import type { ArchCompare } from "$lib/protocol/generated/ArchCompare";
import type { ArchEdge } from "$lib/protocol/generated/ArchEdge";
import type { ArchFinding } from "$lib/protocol/generated/ArchFinding";
import type { ArchFindingKind } from "$lib/protocol/generated/ArchFindingKind";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import type { ArchPart } from "$lib/protocol/generated/ArchPart";
import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
import type { Freshness } from "$lib/protocol/generated/Freshness";
import type { PillTone } from "$lib/pillTone";
import type { MapChange, PartMark } from "./archChange";
import { systemName, type TileModel, type Upward } from "./archLayout";
import type { MapLens } from "./archState";

export interface Badge {
  text: string;
  short: string;
  tone: PillTone;
}

export interface Overlays {
  change: MapChange | null;
  docs: boolean;
}

const FRESHNESS: Readonly<Record<Freshness, Badge>> = {
  current: { text: "doc current", short: "doc current", tone: "success" },
  aging: { text: "doc aging", short: "doc aging", tone: "warning" },
  out_of_date: { text: "doc out of date", short: "doc out of date", tone: "risk-high" },
  unknown: { text: "doc freshness unknown", short: "doc unknown", tone: "neutral" },
};

const NO_DOC: Badge = { text: "no doc", short: "no doc", tone: "neutral" };

const FINDING_TITLE: Readonly<Record<ArchFindingKind, string>> = {
  layering: "Layers",
  central_part: "Central part",
  port_bypass: "Skips a declared port",
  unreferenced_folder: "Unreferenced folder",
};

export function findingTitle(kind: ArchFindingKind, checkFirst: boolean): string {
  if (kind === "unreferenced_folder" && checkFirst) return "Unreferenced folder, check first";
  return FINDING_TITLE[kind];
}

export function filesText(files: number): string {
  return files === 1 ? "1 file" : `${files} files`;
}

export function releaseName(ref: string): string {
  const at = ref.lastIndexOf("release/");
  return at >= 0 ? ref.slice(at + "release/".length) : ref;
}

function changeBadges(tile: TileModel, change: MapChange | null): Badge[] {
  const mark = change?.marks.get(tile.id);
  if (!change || !mark) return [];
  const pr = change.pr === null ? null : `#${change.pr}`;
  switch (mark) {
    case "new": {
      const text = pr ? `new in ${pr}${tile.files === null ? "" : `, ${filesText(tile.files)}`}` : `new since ${releaseName(change.ref)}`;
      return [{ text, short: text, tone: "success" }];
    }
    case "gone": {
      const text = pr ? `removed in ${pr}` : `gone since ${change.ref}`;
      return [{ text, short: pr ? text : `gone since ${releaseName(change.ref)}`, tone: "neutral" }];
    }
    case "changed": {
      const files = change.files.get(tile.id)?.files;
      const text = files === undefined ? `changed in ${change.ref}` : `changed, ${filesText(files)}`;
      return [{ text, short: text, tone: "risk-med" }];
    }
    case "moved": {
      const from = change.moves.find((move) => move.part === tile.id)?.from ?? "";
      return [{ text: `was in ${from} at ${change.ref}`, short: `was in ${from}`, tone: "warning" }];
    }
    case "importing":
      return [{ text: "imports a changed part", short: "imports a change", tone: "info" }];
  }
}

export function tileBadges(tile: TileModel, overlays: Overlays): Badge[] {
  if (tile.outside || tile.door) return [];
  const badges = changeBadges(tile, overlays.change);
  if (overlays.docs) {
    const state = docState(tile.docId, tile.freshness);
    badges.push(state === "none" ? NO_DOC : FRESHNESS[state]);
  }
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
  if (tile.door) return { rows: [{ text: "outside this part", tone: null }], title: "outside this part" };
  const badges = tileBadges(tile, overlays);
  if (badges.length > 0) {
    return { rows: badges.map((badge) => ({ text: badge.short, tone: badge.tone })), title: badges.map((badge) => badge.text).join(", ") };
  }
  const files = tile.files === null ? "" : filesText(tile.files);
  return { rows: files ? [{ text: files, tone: null }] : [], title: files };
}

export function metaRowCount(overlays: Overlays): number {
  return Math.max(1, (overlays.change ? 1 : 0) + (overlays.docs ? 1 : 0));
}

export function clipText(text: string, max: number): string {
  return text.length > max ? `${text.slice(0, Math.max(1, max - 1))}…` : text;
}

export function tileTone(tile: TileModel, change: MapChange | null): PartMark | "plain" {
  return change?.marks.get(tile.id) ?? "plain";
}

export function mapStatus(map: ArchMap): string {
  if (map.extracting) return "Extracting the map…";
  if (map.commit) return `Map extracted at ${map.commit.slice(0, 7)} · no agent involved`;
  return "No map extracted yet";
}

export function runtimeHint(map: ArchMap): string | null {
  return map.runtime === "missing" ? "er Map runs on Node 18 or later, or Bun. Install one and put it on your PATH, then extract again." : null;
}

export function labelsOf(ids: readonly string[], map: Named): string[] {
  return ids.map((id) => nameOf(id, map));
}

export function joinNames(names: readonly string[]): string {
  if (names.length <= 1) return names[0] ?? "";
  return `${names.slice(0, -1).join(", ")} and ${names[names.length - 1]}`;
}

const short = (sha: string | null) => (sha ? sha.slice(0, 7) : "");

export function overlayNote(overlay: ArchOverlay | null): string | null {
  if (!overlay) return null;
  if (!overlay.available) return overlay.unavailableReason ?? `PR #${overlay.pr} is not available here. Open the PR to fetch it.`;
  if (overlay.extracting) {
    return overlay.head && overlay.mergeBase
      ? `Reading PR #${overlay.pr} at ${short(overlay.head)} against its base ${short(overlay.mergeBase)}. This takes up to a minute.`
      : `Reading PR #${overlay.pr}…`;
  }
  if (overlay.error) return overlay.error;
  const failed = overlay.change?.error;
  return failed ? `The PR's base was not read, so only the calls it adds are drawn: ${failed}` : null;
}

export function staleText(pr: number, map: string, base: string, behind: number): string {
  const commits = behind === 1 ? "1 commit" : `${behind} commits`;
  return `It was drawn at ${short(map)}, and PR #${pr} branched from ${short(base)}, ${commits} later. The PR's changes are read against its base, but parts the base added since ${short(map)} have no tile here, so some of its calls may point at nothing on this map.`;
}

export function callText(edge: Pick<ArchEdge, "from" | "to">, map: Named): string {
  return `${nameOf(edge.from, map)} → ${nameOf(edge.to, map)}`;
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

export type Named = Pick<ArchMap, "parts"> & Partial<Pick<ArchMap, "systems">>;

export function nameOf(id: string, map: Named): string {
  const part = map.parts.find((held) => held.id === id);
  return part ? part.label || id : systemName(id, map.systems);
}

export const FRESHNESS_PILL: Readonly<Record<Freshness, { text: string; tone: PillTone }>> = {
  current: { text: "current", tone: "success" },
  aging: { text: "aging", tone: "warning" },
  out_of_date: { text: "out of date", tone: "risk-high" },
  unknown: { text: "unknown", tone: "neutral" },
};

export function reviewTold(overlay: ArchOverlay, map: Named): string | null {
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

export function findingText(finding: ArchFinding, map: Named, within = false): string {
  if (finding.kind === "layering" && finding.edge) {
    return upwardText(finding.declared ? "breaks" : "points", nameOf(finding.edge.from, map), nameOf(finding.edge.to, map), within);
  }
  if (finding.kind !== "port_bypass" || !finding.edge || !finding.port) return finding.summary;
  return `${nameOf(finding.edge.from, map)} reaches ${nameOf(finding.edge.to, map)} without going through ${nameOf(finding.port, map)}, its declared port.`;
}

export interface PathList {
  shown: string[];
  more: number;
}

export function pathList(paths: readonly string[], max = 2): PathList {
  return { shown: paths.slice(0, max), more: Math.max(0, paths.length - max) };
}

export function stampText(commits: number): string {
  if (commits === 0) return "stamped at the latest commit";
  return commits === 1 ? "stamped 1 commit ago" : `stamped ${commits} commits ago`;
}

interface UpwardText {
  tag: string;
  tone: PillTone;
  title: string;
  color: string;
  chip: string;
  flag: string;
}

export const UPWARD: Readonly<Record<Upward, UpwardText>> = {
  breaks: {
    tag: "goes up a layer",
    tone: "risk-high",
    title: "Breaks a rule: goes up a layer",
    color: "var(--color-error)",
    chip: "Goes up a layer",
    flag: "makes a call that breaks a rule",
  },
  points: {
    tag: "points up",
    tone: "warning",
    title: "Points up a layer",
    color: "var(--color-warning)",
    chip: "Points up a layer",
    flag: "makes a call that points up a layer",
  },
};

export interface FindingLook {
  title: string;
  tone: "error" | "warning" | "info";
  strong: "text-error" | "text-warning" | "text-fg";
}

export function findingLook(finding: Pick<ArchFinding, "kind" | "checkFirst" | "edge" | "declared">): FindingLook {
  if (finding.kind === "layering" && finding.edge) {
    return finding.declared
      ? { title: UPWARD.breaks.chip, tone: "error", strong: "text-error" }
      : { title: UPWARD.points.chip, tone: "warning", strong: "text-warning" };
  }
  return { title: findingTitle(finding.kind, finding.checkFirst), tone: FINDING_TONE[finding.kind], strong: finding.kind === "port_bypass" ? "text-error" : "text-fg" };
}

export function upwardText(upward: Upward, from: string, to: string, within = false): string {
  if (within) return `${from} sits deeper inside than ${to}, so this import points back toward the entry. Folders inside a part have no declared layers, so it breaks no rule.`;
  const said = `${from} is in a lower layer than ${to}, so this reference points up.`;
  return upward === "breaks" ? said : `${said} The layers are inferred, so it breaks no rule. Declare them in architecture.json to make it one.`;
}

export type DocState = Freshness | "none";

export const DOC_STATES: readonly DocState[] = ["current", "aging", "out_of_date", "unknown", "none"];

export function docState(docId: string | null, freshness: Freshness | null): DocState {
  if (docId === null) return "none";
  return freshness ?? "unknown";
}

export function docCounts(parts: readonly Pick<ArchPart, "docId" | "docFreshness">[]): Record<DocState, number> {
  const counts: Record<DocState, number> = { current: 0, aging: 0, out_of_date: 0, unknown: 0, none: 0 };
  for (const part of parts) counts[docState(part.docId, part.docFreshness)] += 1;
  return counts;
}

export function staleDocs(parts: readonly Pick<ArchPart, "docId" | "docFreshness">[]): string[] {
  return [...new Set(parts.filter((part) => part.docId !== null && part.docFreshness === "out_of_date").map((part) => part.docId as string))];
}

export const DOC_PILL: Readonly<Record<DocState, { text: string; tone: PillTone }>> = { ...FRESHNESS_PILL, none: { text: "no doc", tone: "neutral" } };

export const FRESHNESS_BAR: Readonly<Record<Freshness, string>> = {
  current: "var(--color-success)",
  aging: "var(--color-warning)",
  out_of_date: "var(--color-error)",
  unknown: "var(--color-fg-3)",
};

const SUCCESS = "var(--color-success)";
const ERROR = "var(--color-error)";
const IMPORTING = "color-mix(in srgb, var(--color-info) 45%, transparent)";

function upwardItems(upward: Upward | null): LegendItem[] {
  return upward ? [{ mark: "line", color: UPWARD[upward].color, text: UPWARD[upward].chip }] : [];
}

export function legendItems(lens: MapLens, upward: Upward | null = null): LegendItem[] {
  switch (lens) {
    case "pr":
      return [
        { mark: "box", color: SUCCESS, text: "New in the PR" },
        { mark: "box", color: "var(--color-emphasis)", text: "Changed by the PR" },
        { mark: "box", color: IMPORTING, text: "Imports a changed part" },
        { mark: "line", color: SUCCESS, text: "New call" },
        { mark: "line", color: ERROR, text: "New call that breaks a rule" },
        { mark: "dash", color: "var(--color-muted)", text: "Removed call" },
        ...upwardItems(upward),
      ];
    case "release":
      return [
        { mark: "box", color: SUCCESS, text: "New since the release" },
        { mark: "box", color: "var(--color-warning)", text: "Moved layer" },
        { mark: "box", color: "var(--color-muted)", text: "Gone" },
        { mark: "line", color: SUCCESS, text: "New call" },
        { mark: "dash", color: ERROR, text: "Skips a declared port" },
        ...upwardItems(upward),
      ];
    case "docs":
      return [
        { mark: "box", color: SUCCESS, text: "Doc current" },
        { mark: "box", color: "var(--color-warning)", text: "Doc aging" },
        { mark: "box", color: ERROR, text: "Doc out of date" },
        { mark: "dash", color: ERROR, text: "Skips a declared port" },
        ...upwardItems(upward),
      ];
    default:
      return [
        { mark: "dash", color: ERROR, text: "Skips a declared port" },
        ...upwardItems(upward),
        { mark: "line", color: "var(--color-muted)", text: "Calls, thicker for more references" },
      ];
  }
}

export function insideLegend(calls: readonly { bypass: boolean; upward: Upward | null }[] = []): LegendItem[] {
  const kinds = (["breaks", "points"] as const).filter((kind) => calls.some((call) => call.upward === kind));
  return [
    { mark: "dash", color: "var(--color-muted)", text: "Outside this part, the way in and out" },
    ...(calls.some((call) => call.bypass) ? [{ mark: "dash" as const, color: ERROR, text: "Skips a declared port" }] : []),
    ...kinds.flatMap(upwardItems),
    { mark: "line", color: "var(--color-muted)", text: "Imports, thicker for more references" },
  ];
}

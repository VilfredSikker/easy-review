import type { ArchChangedPart } from "$lib/protocol/generated/ArchChangedPart";
import type { ArchCompare } from "$lib/protocol/generated/ArchCompare";
import type { ArchEdge } from "$lib/protocol/generated/ArchEdge";
import type { ArchFinding } from "$lib/protocol/generated/ArchFinding";
import type { ArchLayerMove } from "$lib/protocol/generated/ArchLayerMove";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import type { ArchOverlay } from "$lib/protocol/generated/ArchOverlay";
import type { ArchPart } from "$lib/protocol/generated/ArchPart";
import { upwardOf, type Upward } from "./archLayout";
import { lineKey } from "./archRoute";

export type ChangeLens = "pr" | "release";
export type PartMark = "new" | "gone" | "changed" | "moved" | "importing";
export type Rule = "bypass" | Upward;

export interface RuleChange {
  edge: ArchEdge;
  rule: Rule;
  port: string | null;
}

export interface MapChange {
  lens: ChangeLens;
  pr: number | null;
  ref: string;
  head: string | null;
  base: string | null;
  extraParts: ArchPart[];
  marks: Map<string, PartMark>;
  files: Map<string, ArchChangedPart>;
  moves: ArchLayerMove[];
  newParts: string[];
  goneParts: string[];
  changedParts: string[];
  importing: string[];
  newCalls: ArchEdge[];
  goneCalls: ArchEdge[];
  breaks: RuleChange[];
  points: RuleChange[];
  fixes: RuleChange[];
  sideways: ArchEdge[];
  unreferenced: ArchFinding[];
  unowned: string[];
  unownedMore: number;
  partial: string | null;
}

type MapSide = Pick<ArchMap, "parts" | "ports" | "layersDeclared">;

const portOf = (map: MapSide, edge: ArchEdge) => map.ports.find((port) => port.system === edge.to)?.part ?? null;

function rules(edges: readonly ArchEdge[], bypasses: readonly ArchEdge[], map: MapSide): { breaks: RuleChange[]; points: RuleChange[] } {
  const breaks: RuleChange[] = bypasses.map((edge) => ({ edge, rule: "bypass", port: portOf(map, edge) }));
  const points: RuleChange[] = [];
  const seen = new Set(breaks.map((held) => lineKey(held.edge.from, held.edge.to)));
  for (const edge of edges) {
    const upward = upwardOf(edge, map.layersDeclared);
    if (!upward || seen.has(lineKey(edge.from, edge.to))) continue;
    (upward === "breaks" ? breaks : points).push({ edge, rule: upward, port: null });
  }
  return { breaks, points };
}

function fixesOf(compare: ArchCompare, map: MapSide): RuleChange[] {
  const fixes: RuleChange[] = compare.goneBypasses.map((edge) => ({ edge, rule: "bypass", port: portOf(map, edge) }));
  if (!map.layersDeclared) return fixes;
  const seen = new Set(fixes.map((held) => lineKey(held.edge.from, held.edge.to)));
  for (const edge of compare.goneUpward) if (!seen.has(lineKey(edge.from, edge.to))) fixes.push({ edge, rule: "breaks", port: null });
  return fixes;
}

function empty(lens: ChangeLens, ref: string): MapChange {
  return {
    lens,
    pr: null,
    ref,
    head: null,
    base: null,
    extraParts: [],
    marks: new Map(),
    files: new Map(),
    moves: [],
    newParts: [],
    goneParts: [],
    changedParts: [],
    importing: [],
    newCalls: [],
    goneCalls: [],
    breaks: [],
    points: [],
    fixes: [],
    sideways: [],
    unreferenced: [],
    unowned: [],
    unownedMore: 0,
    partial: null,
  };
}

function compared(change: MapChange, compare: ArchCompare, map: MapSide): MapChange {
  const known = new Set(map.parts.map((part) => part.id));
  const { breaks, points } = rules(compare.newUpward, compare.newBypasses, map);
  return {
    ...change,
    extraParts: [...compare.newParts, ...compare.goneParts].filter((part) => !known.has(part.id)),
    moves: compare.layerMoves,
    newParts: compare.partsAdded,
    goneParts: compare.partsRemoved,
    newCalls: compare.newEdges,
    goneCalls: compare.goneEdges,
    breaks,
    points,
    fixes: fixesOf(compare, map),
    sideways: compare.newSideways,
    unreferenced: compare.newUnreferenced,
  };
}

function marked(change: MapChange): MapChange {
  const marks = new Map<string, PartMark>();
  const put = (ids: readonly string[], mark: PartMark) => {
    for (const id of ids) if (!marks.has(id)) marks.set(id, mark);
  };
  put(change.goneParts, "gone");
  put(change.newParts, "new");
  put(change.changedParts, "changed");
  put(
    change.moves.map((move) => move.part),
    "moved",
  );
  put(change.importing, "importing");
  return { ...change, marks };
}

export function prChange(overlay: ArchOverlay, map: MapSide): MapChange {
  const base: MapChange = {
    ...empty("pr", `PR #${overlay.pr}`),
    pr: overlay.pr,
    head: overlay.head,
    base: overlay.mergeBase,
    files: new Map(overlay.changed.map((held) => [held.part, held])),
    changedParts: overlay.touched,
    importing: overlay.importing,
    unowned: overlay.unowned,
    unownedMore: overlay.unownedMore,
  };
  const compare = overlay.change;
  if (compare && compare.error === null) return marked(compared(base, compare, map));
  const { breaks, points } = rules(overlay.newEdges, overlay.newBypasses, map);
  return marked({ ...base, newCalls: overlay.newEdges, breaks, points, partial: compare?.error ?? null });
}

export function releaseChange(compare: ArchCompare, map: MapSide): MapChange {
  return marked({ ...compared(empty("release", compare.otherRef), compare, map), head: compare.commit, base: compare.otherCommit });
}

export function changesNothing(change: MapChange): boolean {
  return (
    change.newParts.length === 0 &&
    change.goneParts.length === 0 &&
    change.changedParts.length === 0 &&
    change.moves.length === 0 &&
    change.newCalls.length === 0 &&
    change.goneCalls.length === 0 &&
    change.breaks.length === 0 &&
    change.fixes.length === 0
  );
}

export function ruleOf(change: MapChange | null, key: string): RuleChange | null {
  if (!change) return null;
  return [...change.breaks, ...change.points].find((held) => lineKey(held.edge.from, held.edge.to) === key) ?? null;
}

export function fixOf(change: MapChange | null, key: string): RuleChange | null {
  return change?.fixes.find((held) => lineKey(held.edge.from, held.edge.to) === key) ?? null;
}

export function staleBehind(overlay: ArchOverlay | null, map: Pick<ArchMap, "commit">): number | null {
  if (!overlay || overlay.mapCommit === null || overlay.mapCommit !== map.commit) return null;
  return overlay.mapBehind !== null && overlay.mapBehind > 0 ? overlay.mapBehind : null;
}

import type { ArchEdge } from "$lib/protocol/generated/ArchEdge";
import type { ArchFinding } from "$lib/protocol/generated/ArchFinding";
import type { ArchPart } from "$lib/protocol/generated/ArchPart";
import type { ArchSite } from "$lib/protocol/generated/ArchSite";
import type { ArchSystem } from "$lib/protocol/generated/ArchSystem";
import type { Freshness } from "$lib/protocol/generated/Freshness";
import { lineKey, routeLines, uniteBounds, type Bounds, type Placed, type RoutedLine } from "./archRoute";

export const OUTSIDE_ROW = "Outside systems";
export const WRAP = 6;
export const LABEL_W = 128;
export const PAD_X = 20;
export const PAD_Y = 18;
export const BAND_INSET = 12;
export const BIG_MAP = 20;
export const META_LINE = 13;

export interface Metrics {
  tileW: number;
  tileH: number;
  gapX: number;
  rowGap: number;
  bandGap: number;
}

export const METRICS: Metrics = { tileW: 156, tileH: 50, gapX: 26, rowGap: 16, bandGap: 56 };
export const BIG_METRICS: Metrics = { tileW: 140, tileH: 44, gapX: 18, rowGap: 26, bandGap: 62 };

export type Upward = "breaks" | "points";

export interface TileModel extends Placed {
  label: string;
  files: number | null;
  outside: boolean;
  door: boolean;
  docId: string | null;
  freshness: Freshness | null;
  flag: Upward | null;
}

export interface BandModel {
  key: string;
  label: string;
  outside: boolean;
  y: number;
  height: number;
  count: number;
  tiles: TileModel[];
}

export interface CallModel {
  key: string;
  from: string;
  to: string;
  references: number;
  bypass: boolean;
  port: string | null;
  added: boolean;
  gone: boolean;
  upward: Upward | null;
  sites: ArchSite[];
}

export interface LineModel extends RoutedLine {
  references: number;
  bypass: boolean;
  added: boolean;
  gone: boolean;
  upward: Upward | null;
  weight: number;
  label: string;
}

export interface MapLayout {
  bands: BandModel[];
  lines: LineModel[];
  width: number;
  height: number;
  bounds: Bounds;
  big: boolean;
  metaRows: number;
  calls: CallModel[];
  layers: string[];
}

export interface LayoutInput {
  parts: readonly ArchPart[];
  edges: readonly ArchEdge[];
  findings: readonly ArchFinding[];
  addedEdges?: readonly ArchEdge[];
  addedBypasses?: readonly ArchEdge[];
  goneEdges?: readonly ArchEdge[];
  metaRows?: number;
  hide?: readonly string[];
  layersDeclared?: boolean;
  doors?: ReadonlySet<string>;
  systems?: readonly ArchSystem[];
}

export interface Band {
  key: string;
  label: string;
  outside: boolean;
  ids: string[];
}

export function outsideLabel(id: string, given: string | null = null): string {
  const named = given?.trim() ?? "";
  if (named !== "") return id.startsWith("x-proc-") && !/\s/.test(named) ? `${named} process` : capitalised(named);
  const name = id.startsWith("x-") ? id.slice(2) : id;
  if (name === "disk") return "Disk";
  if (name === "net") return "Network";
  if (name === "ipc") return "IPC";
  if (name.startsWith("proc-")) return `${name.slice(5)} process`;
  if (name.startsWith("svc-")) return capitalised(name.slice(4));
  return name;
}

function capitalised(name: string): string {
  return /^[a-z][a-z]*(\s|-|$)/.test(name) ? name.charAt(0).toUpperCase() + name.slice(1) : name;
}

export function upwardOf(edge: Pick<ArchEdge, "direction" | "allowed">, layersDeclared: boolean): Upward | null {
  if (edge.direction !== "up" || edge.allowed) return null;
  return layersDeclared ? "breaks" : "points";
}

const UPWARD_TEXT: Readonly<Record<Upward, string>> = { breaks: ", goes up a layer", points: ", points up a layer" };

export function bypassPorts(findings: readonly ArchFinding[]): Map<string, string | null> {
  const ports = new Map<string, string | null>();
  for (const finding of findings) {
    if (finding.kind === "port_bypass" && finding.edge) ports.set(lineKey(finding.edge.from, finding.edge.to), finding.port);
  }
  return ports;
}

function layeringDeclared(findings: readonly ArchFinding[]): Map<string, boolean> {
  const declared = new Map<string, boolean>();
  for (const finding of findings) {
    if (finding.kind === "layering" && finding.edge) declared.set(lineKey(finding.edge.from, finding.edge.to), finding.declared);
  }
  return declared;
}

export function bypassKeys(findings: readonly ArchFinding[]): Set<string> {
  return new Set(bypassPorts(findings).keys());
}

export function lineWeight(references: number): number {
  return Math.min(3.2, 1 + Math.log2(1 + Math.max(0, references)) / 2.6);
}

function partBands(parts: readonly ArchPart[]): Band[] {
  const bands: Band[] = [];
  const seen = new Set<string>();
  const ranks = new Map<string, number>();
  for (const part of parts) {
    if (seen.has(part.id)) continue;
    seen.add(part.id);
    const label = part.layer || "Unlayered";
    ranks.set(label, Math.min(ranks.get(label) ?? Infinity, part.rank));
    const band = bands.find((held) => held.label === label);
    if (band) band.ids.push(part.id);
    else bands.push({ key: `layer:${label}`, label, outside: false, ids: [part.id] });
  }
  return bands.sort((a, b) => (ranks.get(a.label) ?? 0) - (ranks.get(b.label) ?? 0));
}

function outsideIds(parts: readonly ArchPart[], edges: readonly ArchEdge[]): string[] {
  const known = new Set(parts.map((part) => part.id));
  const outside = new Set<string>();
  for (const edge of edges) {
    for (const id of [edge.from, edge.to]) if (!known.has(id)) outside.add(id);
  }
  return [...outside].sort();
}

function neighbours(edges: readonly ArchEdge[]): Map<string, string[]> {
  const out = new Map<string, string[]>();
  const link = (a: string, b: string) => {
    const held = out.get(a);
    if (held) held.push(b);
    else out.set(a, [b]);
  };
  for (const edge of edges) {
    if (edge.from === edge.to) continue;
    link(edge.from, edge.to);
    link(edge.to, edge.from);
  }
  for (const list of out.values()) list.sort(compareIds);
  return out;
}

function compareIds(a: string, b: string): number {
  if (a === b) return 0;
  return a < b ? -1 : 1;
}

function centreOf(id: string, others: readonly string[], pos: ReadonlyMap<string, number>): number {
  if (others.length === 0) return pos.get(id) ?? 0;
  return others.reduce((total, other) => total + (pos.get(other) ?? 0), 0) / others.length;
}

function sweepBand(band: Band, near: ReadonlyMap<string, string[]>, pos: Map<string, number>, bandOf: ReadonlyMap<string, number>, from: number) {
  const centre = new Map<string, number>();
  const at = bandOf.get(band.ids[0]) ?? 0;
  for (const id of band.ids) {
    const others = (near.get(id) ?? []).filter((other) => pos.has(other) && bandOf.get(other) !== at);
    const facing = others.filter((other) => bandOf.get(other) === from);
    centre.set(id, centreOf(id, facing.length > 0 ? facing : others, pos));
  }
  band.ids.sort((a, b) => (centre.get(a) ?? 0) - (centre.get(b) ?? 0) || (pos.get(a) ?? 0) - (pos.get(b) ?? 0) || compareIds(a, b));
  place(band, pos);
}

function slotPosition(at: number, count: number): number {
  if (count <= WRAP) return (at + 0.5) / count;
  const rowStart = at - (at % WRAP);
  const rowLength = Math.min(WRAP, count - rowStart);
  return (at - rowStart + 0.5 + (WRAP - rowLength) / 2) / WRAP;
}

interface Span {
  upper: string;
  lower: string;
  weight: number;
}

function spans(edges: readonly ArchEdge[], bandOf: ReadonlyMap<string, number>): Span[][] {
  const out: Span[][] = [];
  const seen = new Set<string>();
  for (const edge of edges) {
    const a = bandOf.get(edge.from);
    const b = bandOf.get(edge.to);
    if (a === undefined || b === undefined || Math.abs(a - b) !== 1) continue;
    const [upper, lower] = a < b ? [edge.from, edge.to] : [edge.to, edge.from];
    const key = lineKey(upper, lower);
    if (seen.has(key)) continue;
    seen.add(key);
    const gap = Math.min(a, b);
    (out[gap] ??= []).push({ upper, lower, weight: Math.round(lineWeight(edge.references) * 10) });
  }
  return out;
}

function crossing(a: Span, b: Span, pos: ReadonlyMap<string, number>): number {
  const top = (pos.get(a.upper) ?? 0) - (pos.get(b.upper) ?? 0);
  const bottom = (pos.get(a.lower) ?? 0) - (pos.get(b.lower) ?? 0);
  return top * bottom < 0 ? a.weight * b.weight : 0;
}

function gapCrossings(list: readonly Span[] | undefined, pos: ReadonlyMap<string, number>): number {
  if (!list) return 0;
  let count = 0;
  for (let i = 0; i < list.length; i++) {
    for (let j = i + 1; j < list.length; j++) count += crossing(list[i], list[j], pos);
  }
  return count;
}

function totalCrossings(gaps: readonly (Span[] | undefined)[], pos: ReadonlyMap<string, number>): number {
  let count = 0;
  for (const list of gaps) count += gapCrossings(list, pos);
  return count;
}

function place(band: Band, pos: Map<string, number>) {
  band.ids.forEach((id, at) => pos.set(id, slotPosition(at, band.ids.length)));
}

function incidence(gaps: readonly (Span[] | undefined)[]): Map<string, Span[]>[] {
  return gaps.map((list) => {
    const at = new Map<string, Span[]>();
    for (const span of list ?? []) {
      for (const id of [span.upper, span.lower]) {
        const held = at.get(id);
        if (held) held.push(span);
        else at.set(id, [span]);
      }
    }
    return at;
  });
}

function swapCrossings(at: ReadonlyMap<string, Span[]> | undefined, pair: readonly string[], between: readonly string[], pos: ReadonlyMap<string, number>): number {
  if (!at) return 0;
  const moving = pair.flatMap((id) => at.get(id) ?? []);
  if (moving.length === 0) return 0;
  const still = between.flatMap((id) => at.get(id) ?? []);
  let count = 0;
  for (let i = 0; i < moving.length; i++) {
    for (let j = i + 1; j < moving.length; j++) count += crossing(moving[i], moving[j], pos);
    for (const other of still) count += crossing(moving[i], other, pos);
  }
  return count;
}

function transpose(ordered: Band[], gaps: readonly (Span[] | undefined)[], pos: Map<string, number>) {
  const at = incidence(gaps);
  for (let pass = 0; pass < ordered.length * 2; pass++) {
    let improved = false;
    ordered.forEach((band, index) => {
      const wraps = band.ids.length > WRAP;
      for (let slot = 0; slot + 1 < band.ids.length; slot++) {
        if (Math.floor(slot / WRAP) !== Math.floor((slot + 1) / WRAP)) continue;
        const pair = [band.ids[slot], band.ids[slot + 1]];
        const [left, right] = [pos.get(pair[0]) ?? 0, pos.get(pair[1]) ?? 0];
        const between = wraps ? band.ids.filter((id) => id !== pair[0] && id !== pair[1] && (pos.get(id) ?? 0) >= left && (pos.get(id) ?? 0) <= right) : [];
        const local = () => swapCrossings(at[index - 1], pair, between, pos) + swapCrossings(at[index], pair, between, pos);
        const before = local();
        if (before === 0) continue;
        pos.set(pair[0], right);
        pos.set(pair[1], left);
        if (local() < before) {
          improved = true;
          [band.ids[slot], band.ids[slot + 1]] = [pair[1], pair[0]];
        } else {
          pos.set(pair[0], left);
          pos.set(pair[1], right);
        }
      }
    });
    if (!improved) return;
  }
}

export function orderBands(bands: readonly Band[], edges: readonly ArchEdge[], sweeps = 4): Band[] {
  const ordered = bands.map((band) => ({ ...band, ids: [...band.ids].sort(compareIds) }));
  const pos = new Map<string, number>();
  const bandOf = new Map<string, number>();
  ordered.forEach((band, index) => {
    place(band, pos);
    for (const id of band.ids) bandOf.set(id, index);
  });
  const sorted = [...edges].sort((a, b) => compareIds(lineKey(a.from, a.to), lineKey(b.from, b.to)));
  const near = neighbours(sorted);
  const gaps = spans(sorted, bandOf);
  let best = { crossings: totalCrossings(gaps, pos), ids: ordered.map((band) => [...band.ids]) };
  for (let sweep = 0; sweep < sweeps; sweep++) {
    const down = sweep % 2 === 0;
    for (const band of down ? ordered : [...ordered].reverse()) {
      if (band.ids.length === 0) continue;
      const index = bandOf.get(band.ids[0]) ?? 0;
      sweepBand(band, near, pos, bandOf, down ? index - 1 : index + 1);
    }
    const crossings = totalCrossings(gaps, pos);
    if (crossings < best.crossings) best = { crossings, ids: ordered.map((band) => [...band.ids]) };
  }
  ordered.forEach((band, index) => {
    band.ids = best.ids[index];
    place(band, pos);
  });
  transpose(ordered, gaps, pos);
  return ordered;
}

export function systemName(id: string, systems: readonly ArchSystem[] | undefined): string {
  return outsideLabel(id, systems?.find((system) => system.id === id)?.name ?? null);
}

function tileOf(id: string, part: ArchPart | undefined, outside: boolean, door: boolean, systems: readonly ArchSystem[] | undefined): Omit<TileModel, keyof Placed> {
  if (outside || !part) return { label: systemName(id, systems), files: null, outside: true, door: false, docId: null, freshness: null, flag: null };
  return { label: part.label || id, files: door ? null : part.files, outside: false, door, docId: part.docId, freshness: part.docFreshness, flag: null };
}

function placeBands(
  bands: readonly Band[],
  parts: readonly ArchPart[],
  metrics: Metrics,
  doors: ReadonlySet<string>,
  systems: readonly ArchSystem[] | undefined,
): { bands: BandModel[]; width: number; height: number } {
  if (bands.length === 0) return { bands: [], width: 0, height: 0 };
  const byId = new Map<string, ArchPart>();
  for (const part of parts) if (!byId.has(part.id)) byId.set(part.id, part);
  const step = metrics.tileW + metrics.gapX;
  const widest = Math.min(WRAP, Math.max(1, ...bands.map((band) => band.ids.length)));
  const inner = widest * step - metrics.gapX;
  const placed: BandModel[] = [];
  let y = PAD_Y + BAND_INSET;
  bands.forEach((band, index) => {
    const top = y;
    const tiles: TileModel[] = [];
    for (let start = 0; start < band.ids.length; start += WRAP) {
      const row = band.ids.slice(start, start + WRAP);
      const left = LABEL_W + PAD_X + (inner - (row.length * step - metrics.gapX)) / 2;
      row.forEach((id, at) => {
        const look = tileOf(id, byId.get(id), band.outside, doors.has(id), systems);
        tiles.push({ id, x: left + at * step, y, w: metrics.tileW, h: metrics.tileH, band: index, ...look });
      });
      y += metrics.tileH + metrics.rowGap;
    }
    y -= metrics.rowGap;
    const height = y - top + 2 * BAND_INSET;
    placed.push({ key: band.key, label: band.label, outside: band.outside, y: top - BAND_INSET, height, count: band.ids.length, tiles });
    y += metrics.bandGap;
  });
  return { bands: placed, width: LABEL_W + 2 * PAD_X + inner, height: y - metrics.bandGap + BAND_INSET + PAD_Y };
}

function changeText(held: Merged | undefined): string {
  if (held?.gone) return ", removed";
  return held?.added ? ", new" : "";
}

interface Merged {
  edge: ArchEdge;
  added: boolean;
  gone: boolean;
}

function mergedEdges(input: LayoutInput): Merged[] {
  const out = new Map<string, Merged>();
  for (const edge of input.edges) out.set(lineKey(edge.from, edge.to), { edge, added: false, gone: false });
  for (const edge of [...(input.addedEdges ?? []), ...(input.addedBypasses ?? [])]) {
    const key = lineKey(edge.from, edge.to);
    out.set(key, { edge: out.get(key)?.edge ?? edge, added: true, gone: false });
  }
  for (const edge of input.goneEdges ?? []) {
    const key = lineKey(edge.from, edge.to);
    const held = out.get(key);
    if (!held?.added) out.set(key, { edge: held?.edge ?? edge, added: false, gone: true });
  }
  return [...out.entries()].sort(([a], [b]) => compareIds(a, b)).map(([, held]) => held);
}

function referencesText(count: number): string {
  return count === 1 ? "1 reference" : `${count} references`;
}

export function layoutMap(input: LayoutInput): MapLayout {
  const merged = mergedEdges(input);
  const edges = merged.map(({ edge }) => edge);
  const all = partBands(input.parts);
  const outside = outsideIds(input.parts, edges);
  if (outside.length > 0) all.push({ key: "outside", label: OUTSIDE_ROW, outside: true, ids: outside });
  const hidden = new Set(input.hide ?? []);
  const grouped = all.filter((band) => !hidden.has(band.label));
  const big = input.parts.length > BIG_MAP;
  const base = big ? BIG_METRICS : METRICS;
  const metaRows = Math.max(1, input.metaRows ?? 1);
  const metrics = { ...base, tileH: base.tileH + (metaRows - 1) * META_LINE };
  const placed = placeBands(orderBands(grouped, edges), input.parts, metrics, input.doors ?? new Set(), input.systems);
  const tiles = new Map(placed.bands.flatMap((band) => band.tiles).map((tile) => [tile.id, tile]));
  const ports = bypassPorts(input.findings);
  const bypass = new Set(ports.keys());
  for (const edge of input.addedBypasses ?? []) bypass.add(lineKey(edge.from, edge.to));
  const declared = input.layersDeclared ?? false;
  const declaredAt = layeringDeclared(input.findings);
  const calls = merged.map(({ edge, added, gone }): CallModel => {
    const key = lineKey(edge.from, edge.to);
    return {
      key,
      from: edge.from,
      to: edge.to,
      references: edge.references,
      bypass: !gone && bypass.has(key),
      port: ports.get(key) ?? null,
      added,
      gone,
      upward: gone ? null : upwardOf(edge, declaredAt.get(key) ?? declared),
      sites: edge.sites,
    };
  });
  for (const call of calls) {
    const tile = tiles.get(call.from);
    if (!tile || tile.outside || tile.door || call.gone) continue;
    if (call.bypass || call.upward === "breaks") tile.flag = "breaks";
    else if (call.upward === "points" && tile.flag === null) tile.flag = "points";
  }
  const upwardByKey = new Map(calls.map((call) => [call.key, call.upward]));
  const byKey = new Map(merged.map((held) => [lineKey(held.edge.from, held.edge.to), held]));
  const routed = routeLines(tiles, edges);
  const lines = routed.lines.map((line): LineModel => {
    const held = byKey.get(line.key);
    const isBypass = !(held?.gone ?? false) && bypass.has(line.key);
    const upward = upwardByKey.get(line.key) ?? null;
    const references = held?.edge.references ?? 0;
    const names = `${tiles.get(line.from)?.label ?? line.from} to ${tiles.get(line.to)?.label ?? line.to}`;
    const change = changeText(held);
    return {
      ...line,
      references,
      bypass: isBypass,
      added: held?.added ?? false,
      gone: held?.gone ?? false,
      upward,
      weight: lineWeight(references),
      label: `${names}${isBypass ? ", around its port" : ""}${upward ? UPWARD_TEXT[upward] : ""}${change}, ${referencesText(references)}`,
    };
  });
  const frame: Bounds = { x: 0, y: 0, width: placed.width, height: placed.height };
  return {
    bands: placed.bands,
    lines,
    width: placed.width,
    height: placed.height,
    bounds: routed.extent ? uniteBounds(frame, routed.extent) : frame,
    big,
    metaRows,
    calls,
    layers: all.map((band) => band.label),
  };
}

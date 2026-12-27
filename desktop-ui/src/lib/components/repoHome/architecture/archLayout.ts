import type { ArchEdge } from "$lib/protocol/generated/ArchEdge";
import type { ArchFinding } from "$lib/protocol/generated/ArchFinding";
import type { ArchPart } from "$lib/protocol/generated/ArchPart";
import type { Freshness } from "$lib/protocol/generated/Freshness";

export const TILE_W = 156;
export const TILE_H = 60;
export const GAP_X = 28;
export const ROW_GAP = 56;
export const LABEL_W = 128;
export const PAD = 16;
export const OUTSIDE_ROW = "Outside systems";

export interface TileModel {
  id: string;
  label: string;
  files: number | null;
  outside: boolean;
  docId: string | null;
  freshness: Freshness | null;
  x: number;
  y: number;
}

export interface RowModel {
  key: string;
  label: string;
  outside: boolean;
  y: number;
  tiles: TileModel[];
}

export interface LineModel {
  key: string;
  from: string;
  to: string;
  references: number;
  bypass: boolean;
  added: boolean;
  path: string;
  label: string;
}

export interface MapLayout {
  rows: RowModel[];
  lines: LineModel[];
  width: number;
  height: number;
}

export interface LayoutInput {
  parts: readonly ArchPart[];
  edges: readonly ArchEdge[];
  findings: readonly ArchFinding[];
  addedEdges?: readonly ArchEdge[];
  addedBypasses?: readonly ArchEdge[];
}

const edgeKey = (from: string, to: string) => `${from}\u0000${to}`;

export function outsideLabel(id: string): string {
  const name = id.startsWith("x-") ? id.slice(2) : id;
  if (name === "disk") return "Disk";
  if (name === "net") return "Network";
  if (name === "ipc") return "IPC";
  if (name.startsWith("proc-")) return `${name.slice(5)} process`;
  if (name.startsWith("svc-")) return name.slice(4);
  return name;
}

export function bypassKeys(findings: readonly ArchFinding[], edges: readonly ArchEdge[]): Set<string> {
  const keys = new Set<string>();
  for (const finding of findings) {
    if (finding.kind !== "port_bypass" || finding.parts.length < 2) continue;
    const [from, port] = finding.parts;
    for (const edge of edges) {
      if (edge.from === from && finding.summary === `Reaches ${edge.to} without going through ${port}`) {
        keys.add(edgeKey(edge.from, edge.to));
      }
    }
  }
  return keys;
}

function partRows(parts: readonly ArchPart[]): { label: string; parts: ArchPart[] }[] {
  const rows: { label: string; parts: ArchPart[] }[] = [];
  const seen = new Set<string>();
  for (const part of parts) {
    if (seen.has(part.id)) continue;
    seen.add(part.id);
    const label = part.layer || "Unlayered";
    const row = rows.find((held) => held.label === label);
    if (row) row.parts.push(part);
    else rows.push({ label, parts: [part] });
  }
  return rows;
}

function outsideIds(parts: readonly ArchPart[], edges: readonly ArchEdge[]): string[] {
  const known = new Set(parts.map((part) => part.id));
  const outside = new Set<string>();
  for (const edge of edges) {
    for (const id of [edge.from, edge.to]) if (!known.has(id)) outside.add(id);
  }
  return [...outside].sort();
}

function placeRows(input: LayoutInput, edges: readonly ArchEdge[]): RowModel[] {
  const grouped = partRows(input.parts);
  const outside = outsideIds(input.parts, edges);
  const widest = Math.max(1, outside.length, ...grouped.map((row) => row.parts.length));
  const step = TILE_W + GAP_X;
  const rowAt = (index: number) => PAD + index * (TILE_H + ROW_GAP);
  const xAt = (count: number, index: number) => LABEL_W + ((widest - count) * step) / 2 + index * step;
  const rows: RowModel[] = grouped.map((row, index) => ({
    key: `layer:${row.label}`,
    label: row.label,
    outside: false,
    y: rowAt(index),
    tiles: row.parts.map((part, at) => ({
      id: part.id,
      label: part.label || part.id,
      files: part.files,
      outside: false,
      docId: part.docId,
      freshness: part.docFreshness,
      x: xAt(row.parts.length, at),
      y: rowAt(index),
    })),
  }));
  if (outside.length > 0) {
    const y = rowAt(rows.length);
    rows.push({
      key: "outside",
      label: OUTSIDE_ROW,
      outside: true,
      y,
      tiles: outside.map((id, at) => ({
        id,
        label: outsideLabel(id),
        files: null,
        outside: true,
        docId: null,
        freshness: null,
        x: xAt(outside.length, at),
        y,
      })),
    });
  }
  return rows;
}

export function edgePath(from: TileModel, to: TileModel): string {
  const fromX = from.x + TILE_W / 2;
  const toX = to.x + TILE_W / 2;
  if (from.y === to.y) {
    const top = from.y;
    const lift = Math.min(40, ROW_GAP / 2 + Math.abs(toX - fromX) / 12);
    return `M ${fromX} ${top} C ${fromX} ${top - lift} ${toX} ${top - lift} ${toX} ${top}`;
  }
  const down = from.y < to.y;
  const startY = down ? from.y + TILE_H : from.y;
  const endY = down ? to.y : to.y + TILE_H;
  const mid = (startY + endY) / 2;
  return `M ${fromX} ${startY} C ${fromX} ${mid} ${toX} ${mid} ${toX} ${endY}`;
}

function mergedEdges(input: LayoutInput): { edge: ArchEdge; added: boolean }[] {
  const out = new Map<string, { edge: ArchEdge; added: boolean }>();
  for (const edge of input.edges) out.set(edgeKey(edge.from, edge.to), { edge, added: false });
  for (const edge of [...(input.addedEdges ?? []), ...(input.addedBypasses ?? [])]) {
    const key = edgeKey(edge.from, edge.to);
    out.set(key, { edge: out.get(key)?.edge ?? edge, added: true });
  }
  return [...out.values()];
}

export function layoutMap(input: LayoutInput): MapLayout {
  const merged = mergedEdges(input);
  const rows = placeRows(input, merged.map(({ edge }) => edge));
  const tiles = new Map(rows.flatMap((row) => row.tiles).map((tile) => [tile.id, tile]));
  const bypass = bypassKeys(input.findings, input.edges);
  for (const edge of input.addedBypasses ?? []) bypass.add(edgeKey(edge.from, edge.to));
  const lines: LineModel[] = [];
  for (const { edge, added } of merged) {
    const from = tiles.get(edge.from);
    const to = tiles.get(edge.to);
    if (!from || !to || from === to) continue;
    const key = edgeKey(edge.from, edge.to);
    const isBypass = bypass.has(key);
    lines.push({
      key,
      from: edge.from,
      to: edge.to,
      references: edge.references,
      bypass: isBypass,
      added,
      path: edgePath(from, to),
      label: `${from.label} to ${to.label}${isBypass ? ", around its port" : ""}`,
    });
  }
  const widestRight = Math.max(LABEL_W + TILE_W, ...[...tiles.values()].map((tile) => tile.x + TILE_W));
  return {
    rows,
    lines,
    width: widestRight + PAD,
    height: rows.length === 0 ? 0 : rows[rows.length - 1].y + TILE_H + PAD,
  };
}

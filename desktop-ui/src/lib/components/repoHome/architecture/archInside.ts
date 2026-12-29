import type { ArchEdge } from "$lib/protocol/generated/ArchEdge";
import type { ArchFinding } from "$lib/protocol/generated/ArchFinding";
import type { ArchInside } from "$lib/protocol/generated/ArchInside";
import type { ArchPart } from "$lib/protocol/generated/ArchPart";
import { nameOf, type Named } from "./archText";

export interface InsideView {
  part: string;
  label: string;
  folder: string;
  parts: ArchPart[];
  edges: ArchEdge[];
  findings: ArchFinding[];
  doors: ReadonlySet<string>;
  folders: number;
  files: number;
}

export type InsideState = { kind: "loading" } | { kind: "failed"; text: string } | { kind: "empty" } | { kind: "drawn"; view: InsideView };

export const isFolder = (part: Pick<ArchPart, "paths">) => part.paths.some((path) => path.endsWith("/**"));

export function canOpen(part: Pick<ArchPart, "files"> | null | undefined): boolean {
  return (part?.files ?? 0) > 1;
}

export function insideState(inside: ArchInside | null, map: Named): InsideState {
  if (!inside) return { kind: "loading" };
  if (inside.error) return { kind: "failed", text: inside.error };
  const doors = new Set(inside.doors);
  const own = inside.parts.filter((part) => !doors.has(part.id));
  if (own.length === 0) return { kind: "empty" };
  const folders = own.filter(isFolder).length;
  return {
    kind: "drawn",
    view: {
      part: inside.part,
      label: nameOf(inside.part, map),
      folder: inside.folder,
      parts: inside.parts.map((part) => (doors.has(part.id) ? { ...part, label: nameOf(part.id, map) } : part)),
      edges: inside.edges,
      findings: inside.findings ?? [],
      doors,
      folders,
      files: own.length - folders,
    },
  };
}

const counted = (count: number, one: string, many: string) => `${count} ${count === 1 ? one : many}`;

export function insideSummary(view: Pick<InsideView, "folders" | "files">): string {
  const parts = [view.folders > 0 ? counted(view.folders, "folder", "folders") : null, view.files > 0 ? counted(view.files, "file", "files") : null];
  return `${parts.filter((held) => held !== null).join(" and ")}, by how they import each other`;
}

export function insideName(id: string, view: InsideView | null, map: Named): string {
  const part = view?.parts.find((held) => held.id === id);
  return part ? part.label || id : nameOf(id, map);
}

export function within(view: Pick<InsideView, "parts" | "doors"> | null, from: string, to: string): boolean {
  if (!view) return false;
  const own = (id: string) => !view.doors.has(id) && view.parts.some((part) => part.id === id);
  return own(from) && own(to);
}

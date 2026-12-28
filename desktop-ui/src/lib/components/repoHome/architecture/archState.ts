import type { ArchFindingKind } from "$lib/protocol/generated/ArchFindingKind";
import type { RepoRoute } from "$lib/nav/routes";

export type MapLens = "map" | "pr" | "release" | "docs";
export type Trace = "down" | "up";

export interface EdgeRef {
  from: string;
  to: string;
}

export interface ArchState {
  part: string | null;
  edge: EdgeRef | null;
  trace: Trace | null;
  open: string | null;
  lens: MapLens;
  pr: number | null;
  hide: string[];
  only: ArchFindingKind[];
  q: string;
  full: boolean;
}

export const EMPTY_STATE: ArchState = { part: null, edge: null, trace: null, open: null, lens: "map", pr: null, hide: [], only: [], q: "", full: false };

const LENSES: readonly MapLens[] = ["pr", "release", "docs"];
const KINDS: readonly ArchFindingKind[] = ["layering", "central_part", "port_bypass", "unreferenced_folder"];
const REPLACED: readonly (keyof ArchState)[] = ["hide", "only", "q"];

export const edgeKey = (edge: EdgeRef) => `${edge.from}>${edge.to}`;

export function parseEdge(text: string | undefined): EdgeRef | null {
  if (!text) return null;
  const at = text.indexOf(">");
  if (at <= 0 || at === text.length - 1) return null;
  return { from: text.slice(0, at), to: text.slice(at + 1) };
}

function list(text: string | undefined): string[] {
  return text ? [...new Set(text.split(",").filter((item) => item !== ""))] : [];
}

export function archState(route: Pick<RepoRoute, "part" | "edge" | "trace" | "open" | "lens" | "pr" | "hide" | "only" | "q" | "full">): ArchState {
  const edge = parseEdge(route.edge);
  const part = edge ? null : (route.part ?? null);
  const trace = part !== null && (route.trace === "down" || route.trace === "up") ? route.trace : null;
  const lens = LENSES.find((held) => held === route.lens) ?? "map";
  const pr = lens === "pr" && route.pr && /^\d+$/.test(route.pr) ? Number(route.pr) : null;
  const only = list(route.only).filter((kind): kind is ArchFindingKind => KINDS.includes(kind as ArchFindingKind));
  const open = route.open ? route.open : null;
  return { part, edge, trace, open, lens, pr, hide: list(route.hide), only, q: route.q ?? "", full: route.full === "1" };
}

export function archRoute(project: string, state: ArchState): RepoRoute {
  const route: RepoRoute = { to: "repo", project, page: "architecture" };
  if (state.edge) route.edge = edgeKey(state.edge);
  else if (state.part !== null) {
    route.part = state.part;
    if (state.trace) route.trace = state.trace;
  }
  if (state.open !== null) route.open = state.open;
  if (state.lens !== "map") route.lens = state.lens;
  if (state.lens === "pr" && state.pr !== null) route.pr = String(state.pr);
  if (state.hide.length > 0) route.hide = state.hide.join(",");
  if (state.only.length > 0) route.only = state.only.join(",");
  if (state.q !== "") route.q = state.q;
  if (state.full) route.full = "1";
  return route;
}

export type Patch = Partial<ArchState>;

export function patched(state: ArchState, patch: Patch): ArchState {
  const next = { ...state, ...patch };
  if (patch.part) next.edge = null;
  if (next.edge) next.part = null;
  if (next.part === null) next.trace = null;
  if (next.lens !== "pr") next.pr = null;
  if (patch.open !== undefined && patch.open !== state.open && patch.part === undefined && patch.edge === undefined) {
    next.part = null;
    next.edge = null;
    next.trace = null;
  }
  return next;
}

const CLEARED: readonly (keyof ArchState)[] = ["part", "edge", "trace"];

export function replacesHistory(patch: Patch): boolean {
  const names = Object.keys(patch) as (keyof ArchState)[];
  return (
    names.some((name) => REPLACED.includes(name)) &&
    names.every((name) => REPLACED.includes(name) || (CLEARED.includes(name) && patch[name] === null))
  );
}

export const select = (part: string | null): Patch => ({ part, edge: null, trace: null });
export const selectEdge = (edge: EdgeRef): Patch => ({ part: null, edge, trace: null });
export const CLEAR: Patch = { part: null, edge: null, trace: null };

export function toggled<T>(items: readonly T[], item: T): T[] {
  return items.includes(item) ? items.filter((held) => held !== item) : [...items, item];
}

export function hasSelection(state: ArchState): boolean {
  return state.part !== null || state.edge !== null;
}

export function escapePatch(state: ArchState): Patch | null {
  if (hasSelection(state)) return CLEAR;
  if (state.open !== null) return { open: null };
  return state.full ? { full: false } : null;
}

export const openPart = (part: string): Patch => ({ ...CLEAR, open: part, lens: "map" });
export const leavePart = (part: string | null = null): Patch => ({ part, edge: null, trace: null, open: null });

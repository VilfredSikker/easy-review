import type { ArchFinding } from "$lib/protocol/generated/ArchFinding";
import type { CallModel } from "./archLayout";
import { lineKey } from "./archRoute";
import type { ArchState, Trace } from "./archState";

export interface Link {
  from: string;
  to: string;
}

export interface Focus {
  parts: Set<string>;
  edges: Set<string>;
}

export function reach(links: readonly Link[], start: string, trace: Trace): Set<string> {
  const seen = new Set([start]);
  const stack = [start];
  while (stack.length > 0) {
    const at = stack.pop();
    for (const link of links) {
      const [near, next] = trace === "down" ? [link.from, link.to] : [link.to, link.from];
      if (near === at && !seen.has(next)) {
        seen.add(next);
        stack.push(next);
      }
    }
  }
  return seen;
}

function neighbourhood(links: readonly Link[], id: string): Focus {
  const parts = new Set([id]);
  const edges = new Set<string>();
  for (const link of links) {
    if (link.from !== id && link.to !== id) continue;
    parts.add(link.from);
    parts.add(link.to);
    edges.add(lineKey(link.from, link.to));
  }
  return { parts, edges };
}

function traced(links: readonly Link[], id: string, trace: Trace): Focus {
  const parts = reach(links, id, trace);
  const edges = new Set(links.filter((link) => parts.has(link.from) && parts.has(link.to)).map((link) => lineKey(link.from, link.to)));
  return { parts, edges };
}

function named(findings: readonly ArchFinding[], only: ArchState["only"], bypassed: ReadonlyMap<string, Link>, upward: ReadonlyMap<string, Link>): Focus {
  const parts = new Set<string>();
  const edges = new Set<string>();
  for (const finding of findings) {
    if (!only.includes(finding.kind)) continue;
    for (const part of finding.parts) parts.add(part);
  }
  const flagged = [...(only.includes("port_bypass") ? bypassed : []), ...(only.includes("layering") ? upward : [])];
  for (const [key, link] of flagged) {
    edges.add(key);
    parts.add(link.from);
    parts.add(link.to);
  }
  return { parts, edges };
}

export function focusOf(
  state: Pick<ArchState, "part" | "edge" | "trace" | "only">,
  links: readonly Link[],
  findings: readonly ArchFinding[],
  bypassed: ReadonlyMap<string, Link>,
  upward: ReadonlyMap<string, Link> = new Map(),
): Focus | null {
  if (state.edge) return { parts: new Set([state.edge.from, state.edge.to]), edges: new Set([lineKey(state.edge.from, state.edge.to)]) };
  if (state.part !== null) return state.trace ? traced(links, state.part, state.trace) : neighbourhood(links, state.part);
  if (state.only.length > 0) return named(findings, state.only, bypassed, upward);
  return null;
}

export interface Neighbour {
  id: string;
  key: string;
  references: number;
}

export function callsOf(links: readonly (Link & { references: number })[], id: string, way: "out" | "in"): Neighbour[] {
  return links
    .filter((link) => (way === "out" ? link.from === id : link.to === id) && link.from !== link.to)
    .map((link) => ({ id: way === "out" ? link.to : link.from, key: lineKey(link.from, link.to), references: link.references }))
    .sort((a, b) => b.references - a.references || (a.id < b.id ? -1 : 1));
}

export function findingCall(finding: ArchFinding, calls: readonly CallModel[]): CallModel | null {
  if (!finding.edge || (finding.kind !== "port_bypass" && finding.kind !== "layering")) return null;
  const key = lineKey(finding.edge.from, finding.edge.to);
  const flagged = (call: CallModel) => (finding.kind === "port_bypass" ? call.bypass : call.upward !== null);
  return calls.find((call) => flagged(call) && call.key === key) ?? null;
}

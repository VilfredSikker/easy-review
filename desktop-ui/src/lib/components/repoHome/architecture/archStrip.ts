import type { ArchEdge } from "$lib/protocol/generated/ArchEdge";
import type { ArchMap } from "$lib/protocol/generated/ArchMap";
import { fixOf, type MapChange, type RuleChange } from "./archChange";
import { lineKey } from "./archRoute";
import { edgeKey, select, selectEdge, type ArchState, type Patch } from "./archState";
import { callText, joinNames, labelsOf, nameOf, partsText } from "./archText";

export type Tone = "bad" | "add" | "rm" | "chg" | "mv" | "warn";

export interface Said {
  text: string;
  bold?: boolean;
  tone?: Tone;
}

export interface StripItem {
  key: string;
  mark: string;
  tone: Tone;
  text: string;
  target: Patch;
  part: string | null;
  edge: string | null;
}

type MapSide = Pick<ArchMap, "parts">;

export function callsText(count: number): string {
  return count === 1 ? "1 call" : `${count} calls`;
}

function rulesText(count: number): string {
  return count === 1 ? "1 rule" : `${count} rules`;
}

function counted(said: Said[], verb: string, things: string[]): void {
  if (things.length === 0) return;
  if (said.length > 0) said.push({ text: ", " });
  said.push({ text: `${verb} ` });
  things.forEach((thing, at) => {
    if (at > 0) said.push({ text: " and " });
    said.push({ text: thing, bold: true });
  });
}

export function changedOnly(change: MapChange): string[] {
  return change.changedParts.filter((id) => !change.newParts.includes(id));
}

function prSentence(change: MapChange): Said[] {
  const said: Said[] = [];
  const adds = [change.newParts.length > 0 ? partsText(change.newParts.length) : "", change.newCalls.length > 0 ? callsText(change.newCalls.length) : ""].filter(Boolean);
  const removes = [change.goneParts.length > 0 ? partsText(change.goneParts.length) : "", change.goneCalls.length > 0 ? callsText(change.goneCalls.length) : ""].filter(
    Boolean,
  );
  const changed = changedOnly(change);
  counted(said, "adds", adds);
  counted(said, "removes", removes);
  counted(said, "changes", changed.length > 0 ? [partsText(changed.length)] : []);
  const out: Said[] = [{ text: `${change.ref} ` }];
  if (said.length === 0) out.push({ text: "moves no part or call" });
  else {
    const last = said.map((held) => held.text).lastIndexOf(", ");
    if (last >= 0) said[last] = { text: " and " };
    out.push(...said);
  }
  out.push({ text: "." });
  return [...out, ...rulesSaid(change)];
}

function rulesSaid(change: MapChange): Said[] {
  const fixes = change.fixes.length;
  if (change.breaks.length > 0) {
    return [{ text: " " }, { text: `It breaks ${rulesText(change.breaks.length)}`, bold: true, tone: "bad" }, { text: fixes > 0 ? ` and fixes ${fixes}.` : "." }];
  }
  if (fixes > 0) return [{ text: ` It breaks no rule and fixes ${fixes}.` }];
  if (change.points.length > 0) return [{ text: " " }, { text: `${callsText(change.points.length)} now point up a layer.`, tone: "warn" }];
  return [];
}

function releaseSentence(change: MapChange): Said[] {
  const said: Said[] = [];
  const put = (count: number, bold: string, rest: string) => {
    if (count === 0) return;
    if (said.length > 0) said.push({ text: ", " });
    said.push({ text: bold, bold: true }, { text: ` ${rest}` });
  };
  put(change.newParts.length, partsText(change.newParts.length), "new");
  put(change.goneParts.length, String(change.goneParts.length), "gone");
  put(change.moves.length, String(change.moves.length), "moved layer");
  put(change.newCalls.length, callsText(change.newCalls.length), "new");
  put(change.goneCalls.length, callsText(change.goneCalls.length), "gone");
  const out: Said[] = [{ text: `Since ${change.ref}: ` }];
  if (said.length === 0) out.push({ text: "the parts and their calls are the same." });
  else out.push(...said, { text: "." });
  const breaks = change.breaks.length;
  if (breaks > 0) out.push({ text: " " }, { text: breaks === 1 ? "1 new rule break." : `${breaks} new rule breaks.`, bold: true, tone: "bad" });
  return out;
}

export function changeSentence(change: MapChange): Said[] {
  return change.lens === "pr" ? prSentence(change) : releaseSentence(change);
}

export function folderOf(paths: readonly string[]): string {
  const dirs = paths.map((path) => path.split("/").slice(0, -1));
  if (dirs.length === 0) return "";
  const common: string[] = [];
  for (let at = 0; at < dirs[0].length; at++) {
    if (dirs.some((dir) => dir[at] !== dirs[0][at])) break;
    common.push(dirs[0][at]);
  }
  return common.join("/");
}

export function nothingText(change: MapChange): string {
  if (change.unowned.length === 0) return `${change.ref} changes no file a part covers. Nothing on the map moves.`;
  const shown = change.unowned.slice(0, 3);
  const more = change.unowned.length - shown.length + change.unownedMore;
  return `${change.ref} changes only files no part covers: ${shown.join(", ")}${more > 0 ? `, and ${more} more` : ""}. Nothing on the map moves.`;
}

export function ruleText(held: RuleChange, map: MapSide): string {
  const call = callText(held.edge, map);
  if (held.rule === "bypass") return `${call} skips ${held.port ? nameOf(held.port, map) : "its port"}`;
  return held.rule === "breaks" ? `${call} goes up a layer` : `${call} points up a layer`;
}

const FIXES = { bypass: ", fixes a skipped port", upward: ", fixes an upward call" } as const;

function callItem(edge: ArchEdge, mark: string, tone: Tone, text: string): StripItem {
  const ref = { from: edge.from, to: edge.to };
  return { key: `${mark}${lineKey(edge.from, edge.to)}`, mark, tone, text, target: selectEdge(ref), part: null, edge: edgeKey(ref) };
}

function partItem(id: string, mark: string, tone: Tone, text: string): StripItem {
  return { key: `${mark}${id}`, mark, tone, text, target: select(id), part: id, edge: null };
}

export function stripItems(change: MapChange, map: MapSide): StripItem[] {
  const ruled = new Set([...change.breaks, ...change.points].map((held) => lineKey(held.edge.from, held.edge.to)));
  const items: StripItem[] = [
    ...change.breaks.map((held) => callItem(held.edge, "!", "bad", ruleText(held, map))),
    ...change.points.map((held) => callItem(held.edge, "↑", "warn", ruleText(held, map))),
    ...change.newParts.map((id) => partItem(id, "+", "add", nameOf(id, map))),
  ];
  const goneParts = change.goneParts.map((id) => partItem(id, "−", "rm", nameOf(id, map)));
  const moves = change.moves.map((move) => partItem(move.part, "↓", "mv", `${nameOf(move.part, map)} moved from ${move.from} to ${move.to}`));
  const newCalls = change.newCalls.filter((edge) => !ruled.has(lineKey(edge.from, edge.to))).map((edge) => callItem(edge, "+", "add", callText(edge, map)));
  const goneCalls = change.goneCalls.map((edge) => {
    const fix = fixOf(change, lineKey(edge.from, edge.to));
    const why = fix ? FIXES[fix.rule === "bypass" ? "bypass" : "upward"] : "";
    return callItem(edge, "−", "rm", `${callText(edge, map)}${why}`);
  });
  if (change.lens === "release") return [...items, ...goneParts, ...moves, ...newCalls, ...goneCalls];
  const changed = changedOnly(change);
  const touched = changed.length > 0 ? [partItem(changed[0], "~", "chg", joinNames(labelsOf(changed, map)))] : [];
  const unreferenced = change.unreferenced
    .filter((finding) => finding.parts.length > 0)
    .map((finding, index) => ({ ...partItem(finding.parts[0], "?", "mv", `${folderOf(finding.paths)} unreferenced`), key: `?${index}` }));
  return [...items, ...newCalls, ...goneParts, ...goneCalls, ...moves, ...touched, ...unreferenced];
}

export function itemOn(item: StripItem, state: Pick<ArchState, "part" | "edge">): boolean {
  if (item.edge !== null) return state.edge !== null && edgeKey(state.edge) === item.edge;
  return item.part !== null && state.part === item.part;
}

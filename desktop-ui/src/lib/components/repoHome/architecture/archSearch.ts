import type { ArchFileHit } from "$lib/protocol/generated/ArchFileHit";

export interface Searchable {
  id: string;
  label: string;
  paths?: readonly string[];
}

export interface Hit {
  id: string;
  label: string;
  at: number;
  field: "label" | "id";
}

export const SEARCH_LIMIT = 6;
export const PATH_LIMIT = 3;
export const FILE_LIMIT = 4;
export const FILE_QUERY_MIN = 2;
export const SEARCH_DEBOUNCE_MS = 180;

export type OptionGroup = "parts" | "paths" | "files";

export interface SearchOption {
  group: OptionGroup;
  id: string;
  text: string;
  key: string;
}

function score(item: Searchable, query: string): Hit | null {
  const label = item.label.toLowerCase().indexOf(query);
  if (label >= 0) return { id: item.id, label: item.label, at: label, field: "label" };
  const id = item.id.toLowerCase().indexOf(query);
  return id >= 0 ? { id: item.id, label: item.label, at: id, field: "id" } : null;
}

export function searchParts(items: readonly Searchable[], text: string, limit = SEARCH_LIMIT): Hit[] {
  const query = text.trim().toLowerCase();
  if (query === "") return [];
  const hits: Hit[] = [];
  for (const item of items) {
    const hit = score(item, query);
    if (hit) hits.push(hit);
  }
  hits.sort((a, b) => Number(a.at !== 0) - Number(b.at !== 0) || Number(a.field !== "label") - Number(b.field !== "label") || a.label.localeCompare(b.label));
  return hits.slice(0, limit);
}

function pathHit(item: Searchable, query: string): string | null {
  return item.paths?.find((path) => path.toLowerCase().includes(query)) ?? null;
}

export function matches(item: Searchable, text: string): boolean {
  const query = text.trim().toLowerCase();
  return query !== "" && (score(item, query) !== null || pathHit(item, query) !== null);
}

export function searchOptions(items: readonly Searchable[], files: readonly ArchFileHit[], text: string): SearchOption[] {
  const query = text.trim().toLowerCase();
  if (query === "") return [];
  const parts = searchParts(items, text).map((hit): SearchOption => {
    const shown = hit.field === "label" ? hit.label : hit.id;
    return { group: "parts", id: hit.id, text: shown, key: `parts:${hit.id}` };
  });
  const paths: SearchOption[] = [];
  for (const item of items) {
    if (paths.length >= PATH_LIMIT) break;
    for (const path of item.paths ?? []) {
      if (paths.length >= PATH_LIMIT) break;
      if (path.toLowerCase().includes(query)) paths.push({ group: "paths", id: item.id, text: path, key: `paths:${item.id}:${path}` });
    }
  }
  const listed = files
    .filter((file) => file.path.toLowerCase().includes(query))
    .slice(0, FILE_LIMIT)
    .map((file): SearchOption => ({ group: "files", id: file.part, text: file.path, key: `files:${file.path}` }));
  return [...parts, ...paths, ...listed];
}

export function fileQuery(text: string): string | null {
  const query = text.trim();
  return query.length >= FILE_QUERY_MIN ? query : null;
}

export interface Marked {
  before: string;
  match: string;
  after: string;
}

export function marked(text: string, query: string): Marked {
  const at = text.toLowerCase().indexOf(query.trim().toLowerCase());
  if (at < 0 || query.trim() === "") return { before: text, match: "", after: "" };
  const end = at + query.trim().length;
  return { before: text.slice(0, at), match: text.slice(at, end), after: text.slice(end) };
}

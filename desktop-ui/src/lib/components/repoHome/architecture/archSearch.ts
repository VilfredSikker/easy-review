export interface Searchable {
  id: string;
  label: string;
}

export interface Hit {
  id: string;
  label: string;
  at: number;
  field: "label" | "id";
}

export const SEARCH_LIMIT = 6;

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

export function matches(item: Searchable, text: string): boolean {
  const query = text.trim().toLowerCase();
  return query !== "" && score(item, query) !== null;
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

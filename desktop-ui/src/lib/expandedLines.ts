export interface ExpandedLine {
  path: string;
  text: string;
  id: number;
}

export type ExpandedLineMap = ReadonlyMap<string, ExpandedLine>;

export const NO_EXPANDED_LINES: ExpandedLineMap = new Map();

export function splitLineKey(rowIdentity: string, side: "old" | "new"): string {
  return `${rowIdentity}:${side}`;
}

export function rowIdentityOf(lineKey: string): string {
  return lineKey.replace(/:(?:old|new)$/, "");
}

export function expandedRowHeights(
  lines: ExpandedLineMap,
  rows: readonly { identity: string; height: number }[],
): Map<string, number> {
  const expanded = new Set([...lines.keys()].map(rowIdentityOf));
  if (expanded.size === 0) return new Map();
  return new Map(rows.filter((row) => expanded.has(row.identity)).map((row) => [row.identity, row.height]));
}

export function isLineExpanded(lines: ExpandedLineMap, key: string, text: string): boolean {
  return lines.get(key)?.text === text;
}

export function withExpandedLine(lines: ExpandedLineMap, key: string, line: ExpandedLine): ExpandedLineMap {
  return new Map(lines).set(key, line);
}

export function expandedLinesKey(lines: ExpandedLineMap, path?: string): string {
  return [...lines.values()].flatMap((line) => (path === undefined || line.path === path ? [line.id] : [])).join(",");
}

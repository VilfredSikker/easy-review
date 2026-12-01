import type { LineSnapshot } from "./types";

export interface SplitRow {
  left: LineSnapshot | null;
  right: LineSnapshot | null;
}

export function splitRows(lines: LineSnapshot[]): SplitRow[] {
  const rows: SplitRow[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    if (line.kind === "context" || line.kind === "fold") {
      rows.push({ left: line, right: line });
      i++;
      continue;
    }

    const dels: LineSnapshot[] = [];
    while (i < lines.length && lines[i].kind === "del") {
      dels.push(lines[i]);
      i++;
    }
    const adds: LineSnapshot[] = [];
    while (i < lines.length && lines[i].kind === "add") {
      adds.push(lines[i]);
      i++;
    }

    const maxLen = Math.max(dels.length, adds.length);
    for (let k = 0; k < maxLen; k++) {
      rows.push({
        left: dels[k] ?? null,
        right: adds[k] ?? null,
      });
    }
  }
  return rows;
}

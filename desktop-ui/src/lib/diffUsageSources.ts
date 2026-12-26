import type { CrossFileModel } from "./diffRenderModel";
import type { UsageSource } from "./referenceUsages";
import type { FileView, Line } from "./pageTypes";

function sourceKey(hunkIdx: number, line: Line): string {
  return `${hunkIdx}|${line.kind}|${line.old_num}|${line.new_num}`;
}

interface RowsOfFile {
  byLine: number[][];
  byKey: Map<string, number>;
}

type RowModel = Pick<CrossFileModel, "rows" | "splitRowsByFile">;

function rowsOfFiles(files: FileView[], model: RowModel): Map<string, RowsOfFile> {
  const byPath = new Map<string, RowsOfFile>(files.map((f) => [f.path, { byLine: [], byKey: new Map() }]));
  for (let i = 0; i < model.rows.length; i++) {
    const row = model.rows[i];
    const file = byPath.get(row.filePath);
    if (!file) continue;
    if (row.type === "content-unified") {
      (file.byLine[row.hunkIdx] ??= [])[row.lineIdx] = i;
    } else if (row.type === "content-split") {
      const split = model.splitRowsByFile.get(row.filePath)?.[row.hunkIdx]?.[row.splitRowIdx];
      if (split?.left) file.byKey.set(sourceKey(row.hunkIdx, split.left), i);
      if (split?.right) file.byKey.set(sourceKey(row.hunkIdx, split.right), i);
    }
  }
  return byPath;
}

function rowOfLine(rows: RowsOfFile | undefined, hunkIdx: number, lineIdx: number, line: Line): number {
  if (!rows) return -1;
  const direct = rows.byLine[hunkIdx]?.[lineIdx];
  if (direct !== undefined) return direct;
  return rows.byKey.size > 0 ? (rows.byKey.get(sourceKey(hunkIdx, line)) ?? -1) : -1;
}

/** Syntax highlighting can replace line objects while split rows retain their source anchors. */
export function collectDiffUsageSources(files: FileView[], model: RowModel): UsageSource[] {
  const byPath = rowsOfFiles(files, model);
  const sources: UsageSource[] = [];
  for (const file of files) {
    const rows = byPath.get(file.path);
    for (let h = 0; h < file.hunks.length; h++) {
      for (let l = 0; l < file.hunks[h].lines.length; l++) {
        const line = file.hunks[h].lines[l];
        if (line.kind === "fold") continue;
        sources.push({
          rowIdx: rowOfLine(rows, h, l, line),
          filePath: file.path,
          lineNum: line.new_num ?? line.old_num,
          text: line.text,
          hunkIdx: h,
          lineIdx: l,
        });
      }
    }
  }
  return sources;
}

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

/** Syntax highlighting can replace line objects while split rows retain their source anchors. */
export function collectDiffUsageSources(
  files: FileView[],
  model: Pick<CrossFileModel, "rows" | "splitRowsByFile">,
): UsageSource[] {
  const rowsByPath = new Map<string, RowsOfFile>(files.map((f) => [f.path, { byLine: [], byKey: new Map() }]));
  for (let i = 0; i < model.rows.length; i++) {
    const row = model.rows[i];
    if (row.type === "content-unified") {
      const byLine = rowsByPath.get(row.filePath)?.byLine;
      if (byLine) (byLine[row.hunkIdx] ??= [])[row.lineIdx] = i;
    } else if (row.type === "content-split") {
      const byKey = rowsByPath.get(row.filePath)?.byKey;
      const split = model.splitRowsByFile.get(row.filePath)?.[row.hunkIdx]?.[row.splitRowIdx];
      if (split?.left) byKey?.set(sourceKey(row.hunkIdx, split.left), i);
      if (split?.right) byKey?.set(sourceKey(row.hunkIdx, split.right), i);
    }
  }

  const sources: UsageSource[] = [];
  for (const file of files) {
    const rows = rowsByPath.get(file.path);
    for (let h = 0; h < file.hunks.length; h++) {
      for (let l = 0; l < file.hunks[h].lines.length; l++) {
        const line = file.hunks[h].lines[l];
        if (line.kind === "fold") continue;
        sources.push({
          rowIdx: rows?.byLine[h]?.[l] ?? (rows?.byKey.size ? rows.byKey.get(sourceKey(h, line)) : undefined) ?? -1,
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

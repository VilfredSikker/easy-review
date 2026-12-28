// ADR 0175
export interface AnchorScanRow {
  filePath: string;
}

export interface ComposerAnchorQuery {
  rows: readonly AnchorScanRow[];
  startRow: number;
  filePath: string;
  lastLine: number;
  lineAt: (idx: number) => number | null;
}

export function findComposerAnchorRow(query: ComposerAnchorQuery): number | null {
  const { rows, startRow, filePath, lastLine, lineAt } = query;
  if (startRow < 0 || startRow >= rows.length) return null;
  for (let i = startRow; i < rows.length; i++) {
    if (rows[i].filePath !== filePath) break;
    if (lineAt(i) === lastLine) return i;
  }
  return null;
}

export function foldRowExtras(
  baseOffsets: readonly number[],
  extraAt: (rowIdx: number) => number,
): number[] {
  const rowCount = Math.max(0, baseOffsets.length - 1);
  const offsets = new Array<number>(rowCount + 1);
  offsets[0] = 0;
  for (let i = 0; i < rowCount; i++) {
    const baseH = baseOffsets[i + 1] - baseOffsets[i];
    offsets[i + 1] = offsets[i] + baseH + extraAt(i);
  }
  return offsets;
}

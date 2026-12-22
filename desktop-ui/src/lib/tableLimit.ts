export const MAX_TABLE_CELLS = 20_000;

export class TableBudget {
  private left = MAX_TABLE_CELLS;

  fits(cells: number): boolean {
    return cells <= this.left;
  }

  take(cells: number): boolean {
    if (!this.fits(cells)) return false;
    this.left -= cells;
    return true;
  }
}

export function leadingTableCells(src: string): number {
  const headerEnd = src.indexOf("\n");
  if (headerEnd < 0) return 0;
  const delimiterEnd = src.indexOf("\n", headerEnd + 1);
  const delimiter = src.slice(headerEnd + 1, delimiterEnd < 0 ? src.length : delimiterEnd);
  if (!delimiter.includes("-") || !/^[\s|:-]+$/.test(delimiter)) return 0;
  const columns = delimiter.split("|").length;
  let cells = columns;
  let at = delimiterEnd < 0 ? src.length : delimiterEnd + 1;
  while (at < src.length && cells <= MAX_TABLE_CELLS) {
    const next = src.indexOf("\n", at);
    const end = next < 0 ? src.length : next;
    if (!src.slice(at, end).trim()) break;
    cells += columns;
    at = end + 1;
  }
  return cells;
}

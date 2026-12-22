export const MAX_TABLE_CELLS = 20_000;

export class TableBudget {
  private left = MAX_TABLE_CELLS;

  get remaining(): number {
    return this.left;
  }

  fits(cells: number): boolean {
    return cells <= this.left;
  }

  take(cells: number): boolean {
    if (!this.fits(cells)) return false;
    this.left -= cells;
    return true;
  }
}

const DELIMITER_RE = /^ {0,3}(?:\| *)?:?-+:? *(?:\| *:?-+:? *)*(?:\| *)?$/;

function lineEnd(src: string, from: number): number {
  const end = src.indexOf("\n", from);
  return end < 0 ? src.length : end;
}

export function leadingTableCells(src: string, limit: number): number {
  const headerEnd = lineEnd(src, 0);
  const delimiterEnd = lineEnd(src, headerEnd + 1);
  const delimiter = src.slice(headerEnd + 1, delimiterEnd);
  if (!/[:|]/.test(delimiter) || !DELIMITER_RE.test(delimiter)) return 0;
  const columns = delimiter.split("|").length;
  let cells = columns;
  let at = delimiterEnd + 1;
  while (at < src.length && cells <= limit) {
    const end = lineEnd(src, at);
    if (!src.slice(at, end).trim()) break;
    cells += columns;
    at = end + 1;
  }
  return cells;
}

export function untilBlankLine(src: string): string {
  const blank = /\n[ \t]*\n/.exec(src);
  return blank ? src.slice(0, blank.index) : src;
}

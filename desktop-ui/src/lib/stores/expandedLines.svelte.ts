import { isLineExpanded, NO_EXPANDED_LINES, withExpandedLine, type ExpandedLineMap } from "$lib/expandedLines";

class ExpandedLines {
  #lines = $state.raw<ExpandedLineMap>(NO_EXPANDED_LINES);
  #lastId = 0;

  get lines(): ExpandedLineMap {
    return this.#lines;
  }

  has(key: string, text: string): boolean {
    return isLineExpanded(this.#lines, key, text);
  }

  expand(key: string, path: string, text: string): void {
    this.#lines = withExpandedLine(this.#lines, key, { path, text, id: ++this.#lastId });
  }

  clear(): void {
    this.#lines = NO_EXPANDED_LINES;
  }
}

export const expandedLines = new ExpandedLines();

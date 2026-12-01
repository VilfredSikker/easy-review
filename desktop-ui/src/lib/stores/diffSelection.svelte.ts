
import { selectionRangeHint } from "./selectionRangeHint";
import { DRAG_SLOP_PX, exceededDragSlop as slopExceeded } from "$lib/dragSlop";

export type SelectionKind = "comment" | "question" | "note";
export type SelectionSide = "old" | "new" | null;

export { DRAG_SLOP_PX };

class DiffSelection {
  start = $state<number | null>(null);
  end = $state<number | null>(null);
  kind = $state<SelectionKind>("comment");
  text = $state("");
  dragging = $state(false);
  file = $state<string | null>(null);
  side = $state<SelectionSide>(null);
  startRowIdx = $state<number | null>(null);
  startFileIndex = $state<number | null>(null);
  anchorClientX = $state(0);
  anchorClientY = $state(0);
  focusPending = $state(false);

  begin(
    line: number,
    shift: boolean,
    e?: MouseEvent,
    { file, side = null, startRowIdx }: { file?: string | null; side?: SelectionSide; startRowIdx?: number | null } = {},
  ) {
    if (e) {
      e.preventDefault();
      this.anchorClientX = e.clientX;
      this.anchorClientY = e.clientY;
    }
    if (shift && this.start !== null && this.file === file && this.side === side) {
      this.end = line;
    } else {
      this.start = line;
      this.end = line;
      this.file = file ?? this.file;
      this.side = side;
      this.startRowIdx = startRowIdx ?? null;
      this.focusPending = true;
    }
    this.dragging = true;
  }

  exceededDragSlop(e: MouseEvent): boolean {
    return slopExceeded(this.anchorClientX, this.anchorClientY, e.clientX, e.clientY);
  }

  extend(line: number, side: SelectionSide = this.side) {
    if (!this.dragging) return;
    if (side !== this.side) return;
    this.end = line;
  }

  finish() {
    this.dragging = false;
  }

  sel(line: number, side: SelectionSide = null): boolean {
    if (this.start === null || this.end === null) return false;
    if (side !== null && this.side !== side) return false;
    const lo = Math.min(this.start, this.end);
    const hi = Math.max(this.start, this.end);
    return line >= lo && line <= hi;
  }

  first(): number {
    return Math.min(this.start ?? 0, this.end ?? 0);
  }
  last(): number {
    return Math.max(this.start ?? 0, this.end ?? 0);
  }

  selectionKey(): string | null {
    if (this.start === null || this.end === null || this.file === null) return null;
    return `${this.file}:${this.first()}-${this.last()}:${this.kind}:${this.side ?? ""}`;
  }

  rangeLabel(): string {
    if (this.start === null) return "";
    return this.first() === this.last()
      ? `Line ${this.first()}`
      : `Lines ${this.first()}–${this.last()}`;
  }

  rangeHint(): string {
    return selectionRangeHint(this.start, this.end);
  }

  clear() {
    this.start = null;
    this.end = null;
    this.text = "";
    this.kind = "comment";
    this.dragging = false;
    this.side = null;
    this.startRowIdx = null;
    this.startFileIndex = null;
    this.focusPending = false;
  }

  get hasSelection(): boolean {
    return this.start !== null;
  }

  get composerOpen(): boolean {
    return this.hasSelection && !this.dragging;
  }

  get active(): boolean {
    return this.hasSelection;
  }
}

export const diffSel = new DiffSelection();

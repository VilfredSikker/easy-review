// ADR 0128
import { ConfirmGate } from "./confirmGate";

export interface PinRow {
  id: string;
  text: string;
}

export interface PinDeleteTarget {
  id: string;
  index: number;
  text: string;
}

export const PIN_DELETE_WINDOW_MS = 10_000;

export function pinDeleteTarget(rows: readonly PinRow[], id: unknown): PinDeleteTarget | null {
  if (typeof id !== "string" || id === "") return null;
  const at = rows.findIndex((row) => row.id === id);
  if (at < 0) return null;
  return { id, index: at + 1, text: rows[at].text };
}

export class PinDeleteConfirm {
  private pending: PinDeleteTarget | null = null;
  private readonly gate: ConfirmGate;

  constructor(
    private readonly onChange: (target: PinDeleteTarget | null) => void,
    windowMs = PIN_DELETE_WINDOW_MS,
  ) {
    this.gate = new ConfirmGate(windowMs, (armed) => {
      if (!armed) this.set(null);
    });
  }

  get target(): PinDeleteTarget | null {
    return this.pending;
  }

  request(rows: readonly PinRow[], id: unknown): boolean {
    const target = pinDeleteTarget(rows, id);
    if (target === null) return false;
    this.gate.arm();
    this.set(target);
    return true;
  }

  confirm(rows: readonly PinRow[]): string | null {
    const pending = this.pending;
    this.cancel();
    if (pending === null) return null;
    return rows.some((row) => row.id === pending.id) ? pending.id : null;
  }

  cancel() {
    this.gate.reset();
    this.set(null);
  }

  private set(target: PinDeleteTarget | null) {
    if (this.pending === target) return;
    this.pending = target;
    this.onChange(target);
  }
}

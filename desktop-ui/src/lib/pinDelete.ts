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

export interface PinDeleteOptions {
  windowMs?: number;
  armDelayMs?: number;
  cooldownMs?: number;
  now?: () => number;
}

export const PIN_DELETE_WINDOW_MS = 10_000;
export const PIN_DELETE_ARM_DELAY_MS = 500;
export const PIN_DELETE_COOLDOWN_MS = 3_000;
const MAX_STRIKES = 6;

export function pinDeleteTarget(rows: readonly PinRow[], id: unknown): PinDeleteTarget | null {
  if (typeof id !== "string" || id === "") return null;
  const at = rows.findIndex((row) => row.id === id);
  if (at < 0) return null;
  return { id, index: at + 1, text: rows[at].text };
}

export class PinDeleteConfirm {
  private pending: PinDeleteTarget | null = null;
  private armedAt = 0;
  private refuseUntil = 0;
  private strikes = 0;
  private readonly gate: ConfirmGate;
  private readonly armDelayMs: number;
  private readonly cooldownMs: number;
  private readonly now: () => number;

  constructor(
    private readonly onChange: (target: PinDeleteTarget | null) => void,
    private readonly onDelete: (id: string) => void,
    options: PinDeleteOptions = {},
  ) {
    this.armDelayMs = options.armDelayMs ?? PIN_DELETE_ARM_DELAY_MS;
    this.cooldownMs = options.cooldownMs ?? PIN_DELETE_COOLDOWN_MS;
    this.now = options.now ?? Date.now;
    this.gate = new ConfirmGate(options.windowMs ?? PIN_DELETE_WINDOW_MS, (armed) => {
      if (!armed) this.dismiss();
    });
  }

  get target(): PinDeleteTarget | null {
    return this.pending;
  }

  get ready(): boolean {
    return this.pending !== null && this.now() - this.armedAt >= this.armDelayMs;
  }

  request(rows: readonly PinRow[], id: unknown): boolean {
    if (this.pending !== null) return false;
    if (this.now() < this.refuseUntil) return false;
    const target = pinDeleteTarget(rows, id);
    if (target === null) return false;
    this.armedAt = this.now();
    this.gate.arm();
    this.set(target);
    return true;
  }

  confirm(rows: readonly PinRow[]): boolean {
    const pending = this.pending;
    if (pending === null || !this.ready) return false;
    this.set(null);
    this.gate.reset();
    this.strikes = 0;
    if (!rows.some((row) => row.id === pending.id)) return false;
    this.onDelete(pending.id);
    return true;
  }

  cancel() {
    this.gate.reset();
    this.dismiss();
  }

  retain(rows: readonly PinRow[]) {
    const pending = this.pending;
    if (pending !== null && !rows.some((row) => row.id === pending.id)) this.cancel();
  }

  private dismiss() {
    if (this.pending === null) return;
    this.strikes = Math.min(this.strikes + 1, MAX_STRIKES);
    this.refuseUntil = this.now() + this.cooldownMs * 2 ** (this.strikes - 1);
    this.set(null);
  }

  private set(target: PinDeleteTarget | null) {
    if (this.pending === target) return;
    this.pending = target;
    this.onChange(target);
  }
}

export function handlePinDeletePayload(
  data: Record<string, unknown>,
  confirm: PinDeleteConfirm,
  rows: readonly PinRow[],
): boolean {
  if (data.__er_pin_delete !== true) return false;
  confirm.request(rows, data.id);
  return true;
}

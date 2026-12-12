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

export type PinDeleteSource = "page" | "host";

export type PinDeleteEnd = "user" | "page" | "gone";

export type PinDeleteAsk =
  | { ok: true }
  | { ok: false; reason: "busy" | "unknown" }
  | { ok: false; reason: "backoff"; retryInMs: number };

export interface PinDeleteOptions {
  windowMs?: number;
  armDelayMs?: number;
  cooldownMs?: number;
  now?: () => number;
}

const PIN_DELETE_WINDOW_MS = 10_000;
const PIN_DELETE_ARM_DELAY_MS = 500;
const PIN_DELETE_COOLDOWN_MS = 3_000;
const MAX_STRIKES = 6;

export function pinDeleteTarget(rows: readonly PinRow[], id: unknown): PinDeleteTarget | null {
  if (typeof id !== "string" || id === "") return null;
  const at = rows.findIndex((row) => row.id === id);
  if (at < 0) return null;
  return { id, index: at + 1, text: rows[at].text };
}

export class PinDeleteConfirm {
  private pending: PinDeleteTarget | null = null;
  private source: PinDeleteSource = "page";
  private pointerAt: number | null = null;
  private pointerFrom: [number, number] | null = null;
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
      if (!armed) this.end("page");
    });
  }

  get target(): PinDeleteTarget | null {
    return this.pending;
  }

  get readyAt(): number | null {
    if (this.pending === null || this.pointerAt === null) return null;
    return this.pointerAt + this.armDelayMs;
  }

  get ready(): boolean {
    const at = this.readyAt;
    return at !== null && this.now() >= at;
  }

  request(rows: readonly PinRow[], id: unknown, source: PinDeleteSource = "page"): PinDeleteAsk {
    if (this.pending !== null && (source === "page" || this.source === "page")) return { ok: false, reason: "busy" };
    const target = pinDeleteTarget(rows, id);
    if (target === null) return { ok: false, reason: "unknown" };
    if (source === "page" && this.now() < this.refuseUntil) {
      return { ok: false, reason: "backoff", retryInMs: this.refuseUntil - this.now() };
    }
    this.source = source;
    this.pointerAt = null;
    this.pointerFrom = null;
    this.gate.arm();
    this.set(target);
    return { ok: true };
  }

  pointer(x: number, y: number) {
    if (this.pending === null || this.pointerAt !== null) return;
    if (this.pointerFrom === null) {
      this.pointerFrom = [x, y];
      return;
    }
    if (this.pointerFrom[0] !== x || this.pointerFrom[1] !== y) this.pointerAt = this.now();
  }

  confirm(rows: readonly PinRow[]): boolean {
    const pending = this.pending;
    if (pending === null || !this.ready) return false;
    this.set(null);
    this.gate.reset();
    this.strikes = 0;
    this.refuseUntil = 0;
    if (!rows.some((row) => row.id === pending.id)) return false;
    this.onDelete(pending.id);
    return true;
  }

  cancel(why: PinDeleteEnd) {
    this.end(why);
    this.gate.reset();
  }

  retain(rows: readonly PinRow[]) {
    const pending = this.pending;
    if (pending !== null && !rows.some((row) => row.id === pending.id)) this.cancel("gone");
  }

  private end(why: PinDeleteEnd) {
    if (this.pending === null) return;
    if (why !== "gone" && this.source === "page" && this.pointerFrom !== null) {
      this.strikes = Math.min(this.strikes + 1, MAX_STRIKES);
      this.refuseUntil = this.now() + this.cooldownMs * 2 ** (this.strikes - 1);
    }
    this.set(null);
  }

  private set(target: PinDeleteTarget | null) {
    if (this.pending === target) return;
    this.pending = target;
    if (target === null) {
      this.pointerAt = null;
      this.pointerFrom = null;
    }
    this.onChange(target);
  }
}

export function handlePinDeletePayload(
  data: Record<string, unknown>,
  confirm: PinDeleteConfirm,
  rows: readonly PinRow[],
  onRefused: (id: string, retryInMs: number) => void = () => {},
): boolean {
  if (data.__er_pin_delete !== true) return false;
  const ask = confirm.request(rows, data.id, "page");
  if (!ask.ok && ask.reason === "backoff") onRefused(data.id as string, ask.retryInMs);
  return true;
}

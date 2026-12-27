import { ConfirmGate } from "$lib/confirmGate";

export class DeleteConfirm {
  private armed: string | null = null;
  private pending: string | null = null;
  private readonly gate: ConfirmGate;

  constructor(windowMs: number, onArmed: (key: string | null) => void) {
    this.gate = new ConfirmGate(windowMs, (on) => {
      this.armed = on ? this.pending : null;
      onArmed(this.armed);
    });
  }

  confirm(key: string): boolean {
    const confirmed = this.armed === key;
    this.gate.reset();
    if (!confirmed) {
      this.pending = key;
      this.gate.arm();
    }
    return confirmed;
  }

  reset() {
    this.gate.reset();
  }
}

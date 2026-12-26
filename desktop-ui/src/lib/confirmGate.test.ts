import { describe, expect, it } from "bun:test";
import { ConfirmGate } from "./confirmGate";

describe("ConfirmGate", () => {
  it("tells its owner about each change, once", () => {
    const seen: boolean[] = [];
    const gate = new ConfirmGate(60_000, (v) => seen.push(v));
    gate.arm();
    gate.reset();
    gate.reset();
    expect(seen).toEqual([true, false]);
  });

  it("stays armed until it is reset", () => {
    const gate = new ConfirmGate(60_000);
    gate.arm();
    expect(gate.armed).toBe(true);
    gate.reset();
    expect(gate.armed).toBe(false);
  });

  it("lapses on its own after the window", async () => {
    const gate = new ConfirmGate(10);
    gate.arm();
    await new Promise((r) => setTimeout(r, 30));
    expect(gate.armed).toBe(false);
  });

  it("a reset cancels the pending lapse, and a new arm starts a fresh window", async () => {
    const gate = new ConfirmGate(30);
    gate.arm();
    gate.reset();
    gate.arm();
    await new Promise((r) => setTimeout(r, 15));
    expect(gate.armed).toBe(true);
    await new Promise((r) => setTimeout(r, 40));
    expect(gate.armed).toBe(false);
  });
});

import { describe, expect, it } from "bun:test";
import { pendingStep, type PendingInput } from "./pendingTarget";

const model = {
  pillarStartRow: new Map([["p-posting", 0]]),
  fileStartRow: new Map([["src/ledger/posting.ts", 1]]),
};

function input(patch: Partial<PendingInput>): PendingInput {
  return { pillar: null, file: null, shownTab: 1, pillarsKnown: true, model, ...patch };
}

describe("pendingStep", () => {
  it("holds the row of a pillar or a file the model has", () => {
    const pillar = { tab: 1, id: "p-posting" };
    const file = { tab: 1, path: "src/ledger/posting.ts" };
    expect(pendingStep(input({ pillar }))).toEqual({ kind: "hold", target: pillar, row: 0 });
    expect(pendingStep(input({ file }))).toEqual({ kind: "hold", target: file, row: 1 });
  });

  it("drops a pillar the tour does not name, and a file the diff does not have", () => {
    const pillar = { tab: 1, id: "p-gone" };
    const file = { tab: 1, path: "src/ledger/gone.ts" };
    expect(pendingStep(input({ pillar }))).toEqual({ kind: "drop", target: pillar });
    expect(pendingStep(input({ file }))).toEqual({ kind: "drop", target: file });
  });

  it("waits for the tab it was asked on, for files, and for the tour's pillars", () => {
    const pillar = { tab: 1, id: "p-gone" };
    expect(pendingStep(input({ pillar, shownTab: 2 }))).toEqual({ kind: "none" });
    expect(pendingStep(input({ pillar, model: { ...model, fileStartRow: new Map() } }))).toEqual({ kind: "none" });
    expect(pendingStep(input({ pillar, pillarsKnown: false }))).toEqual({ kind: "none" });
    expect(pendingStep(input({}))).toEqual({ kind: "none" });
  });
});

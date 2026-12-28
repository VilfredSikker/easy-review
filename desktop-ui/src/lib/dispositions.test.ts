import { describe, expect, it } from "bun:test";
import { DISPOSITION_CHOICES, dismissArgs } from "./dispositions";

describe("dispositions", () => {
  it("offer the four answers, Fixed first", () => {
    expect(DISPOSITION_CHOICES.map((choice) => choice.kind)).toEqual([
      "fixed",
      "wrong",
      "intentional",
      "does_not_matter",
    ]);
  });

  it("send a trimmed reason, and none when it is blank", () => {
    expect(dismissArgs("f-1", "wrong", "  not reachable ")).toEqual({
      findingId: "f-1",
      disposition: "wrong",
      reason: "not reachable",
    });
    expect(dismissArgs("f-1", "fixed", "   ").reason).toBeNull();
  });
});

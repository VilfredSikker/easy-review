import { describe, expect, test } from "bun:test";
import { handoffNotice } from "./handoff";

describe("handoffNotice", () => {
  test("names the items it copied", () => {
    expect(handoffNotice({ text: "x", included: 1, left_out: 0 })).toEqual({ tone: "success", text: "Prompt copied · 1 item" });
  });

  test("says when the size cap left items out", () => {
    expect(handoffNotice({ text: "x", included: 3, left_out: 2 })).toEqual({
      tone: "info",
      text: "Prompt copied · 3 items; 2 items left out to keep it short",
    });
  });

  test("copies nothing when no item is known", () => {
    expect(handoffNotice({ text: "", included: 0, left_out: 0 }).text).toBe("Nothing to copy as a prompt");
  });
});

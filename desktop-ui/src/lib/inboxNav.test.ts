import { describe, expect, it } from "bun:test";
import { inboxReturnView } from "./inboxNav";

describe("inboxReturnView", () => {
  it("goes back to the view the Inbox was opened from", () => {
    expect(inboxReturnView("diff")).toBe("diff");
    expect(inboxReturnView("settings")).toBe("settings");
    expect(inboxReturnView("overview")).toBe("overview");
  });
  it("falls back to the Overview", () => {
    expect(inboxReturnView(null)).toBe("overview");
    expect(inboxReturnView("inbox")).toBe("overview");
  });
});

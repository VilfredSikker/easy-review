import { describe, expect, it } from "bun:test";
import { ViewSwitchTracker, viewSwitchFields } from "./viewSwitchProfile";

describe("ViewSwitchTracker", () => {
  it("reports nothing for the first view or an unchanged one", () => {
    const t = new ViewSwitchTracker();
    expect(t.observe({ view: "diff", mode: "branch" }, 0)).toBeNull();
    expect(t.observe({ view: "diff", mode: "branch" }, 5)).toBeNull();
  });

  it("reports a mode switch with the input that preceded it", () => {
    const t = new ViewSwitchTracker();
    t.observe({ view: "diff", mode: "branch" }, 0);
    t.noteInput(10);
    const change = t.observe({ view: "diff", mode: "tour" }, 40);
    expect(change).toEqual({
      from_view: "diff",
      to_view: "diff",
      from_mode: "branch",
      to_mode: "tour",
      changed_at: 40,
      input_at: 10,
    });
    expect(viewSwitchFields(change!, 75)).toEqual({
      from_view: "diff",
      to_view: "diff",
      from_mode: "branch",
      to_mode: "tour",
      change_to_paint_ms: 35,
      input_to_paint_ms: 65,
    });
  });

  it("reports a main view switch and marks a missing input", () => {
    const t = new ViewSwitchTracker();
    t.observe({ view: "overview", mode: "branch" }, 0);
    const change = t.observe({ view: "diff", mode: "branch" }, 12);
    expect(change?.from_view).toBe("overview");
    expect(change?.to_view).toBe("diff");
    expect(viewSwitchFields(change!, 20).input_to_paint_ms).toBe(-1);
  });
});

import { describe, expect, it } from "vitest";
import { RecentPendingReviews } from "./recentPendingReviews";

describe("RecentPendingReviews", () => {
  it("shows a review read within the TTL again", () => {
    let now = 0;
    const recent = new RecentPendingReviews<string>(1_000, 4, () => now);
    recent.put("acme/widgets#7", "seven");
    now = 999;
    expect(recent.get("acme/widgets#7")).toBe("seven");
  });

  it("reads again once the TTL has passed", () => {
    let now = 0;
    const recent = new RecentPendingReviews<string>(1_000, 4, () => now);
    recent.put("acme/widgets#7", "seven");
    now = 1_001;
    expect(recent.get("acme/widgets#7")).toBeUndefined();
  });

  it("evicts the least recently used review past the limit", () => {
    const recent = new RecentPendingReviews<string>(1_000, 2, () => 0);
    recent.put("a#1", "one");
    recent.put("a#2", "two");
    expect(recent.get("a#1")).toBe("one");
    recent.put("a#3", "three");
    expect(recent.get("a#2")).toBeUndefined();
    expect(recent.get("a#1")).toBe("one");
    expect(recent.get("a#3")).toBe("three");
  });

  it("reads again once a review is forgotten", () => {
    const recent = new RecentPendingReviews<string>(1_000, 4, () => 0);
    recent.put("a#1", "before submit");
    recent.forget("a#1");
    expect(recent.get("a#1")).toBeUndefined();
  });
});

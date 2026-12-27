import { describe, expect, it } from "bun:test";
import { LiveReads, latestOnly } from "./liveReads";

describe("LiveReads", () => {
  it("asks for another read only when the mark changes", () => {
    const reads = new LiveReads();

    expect(reads.moved("round 1")).toBe(true);
    expect(reads.moved("round 1")).toBe(false);
    expect(reads.moved("round 2")).toBe(true);
  });

  it("reports a run's failure once until it reads again, and retries on the same mark", () => {
    const reads = new LiveReads();
    reads.moved("round 1");

    expect(reads.failedFirst("run-1")).toBe(true);
    expect(reads.moved("round 1")).toBe(true);
    expect(reads.failedFirst("run-1")).toBe(false);
    expect(reads.failedFirst("run-2")).toBe(true);

    reads.succeeded("run-1");
    expect(reads.failedFirst("run-1")).toBe(true);
  });
});

describe("latestOnly", () => {
  it("drops a reply that lands after a newer one was applied", async () => {
    const read = latestOnly<string>();
    const applied: string[] = [];
    let answerFirst: (value: string) => void = () => {};

    read(
      () => new Promise((resolve) => (answerFirst = resolve)),
      (value) => applied.push(value),
    );
    read(
      () => Promise.resolve("newer"),
      (value) => applied.push(value),
    );
    answerFirst("older");
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(applied).toEqual(["newer"]);
  });

  it("applies an older reply when the newer read fails", async () => {
    const read = latestOnly<string>();
    const applied: string[] = [];
    let answerFirst: (value: string) => void = () => {};

    read(
      () => new Promise((resolve) => (answerFirst = resolve)),
      (value) => applied.push(value),
    );
    read(
      () => Promise.reject(new Error("unreadable")),
      (value) => applied.push(value),
    );
    await new Promise((resolve) => setTimeout(resolve, 0));
    answerFirst("older");
    await new Promise((resolve) => setTimeout(resolve, 0));

    expect(applied).toEqual(["older"]);
  });
});

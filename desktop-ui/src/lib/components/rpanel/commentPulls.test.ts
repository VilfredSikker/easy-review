import { describe, expect, it } from "bun:test";
import { CommentPulls, type CommentPullStatus } from "./commentPulls";

const KEY = "0:northwind/ledger:7";
const pulls = () => new CommentPulls(new Map<string, CommentPullStatus>());
const here = () => KEY;
const succeed = () => Promise.resolve();
const fail = () => Promise.reject(new Error("offline"));

describe("CommentPulls", () => {
  it("pulls a PR once when the pull succeeds", async () => {
    const p = pulls();
    expect(p.autoPullDue(KEY)).toBe(true);
    await p.run(KEY, succeed, here);
    expect(p.status(KEY)).toBe("synced");
    p.show(null);
    expect(p.autoPullDue(KEY)).toBe(false);
  });

  it("retries a failed pull once the PR is entered again, not while it stays on screen", async () => {
    const p = pulls();
    p.autoPullDue(KEY);
    await p.run(KEY, fail, here);
    expect(p.status(KEY)).toBe("failed");
    expect(p.autoPullDue(KEY)).toBe(false);
    p.show(null);
    expect(p.autoPullDue(KEY)).toBe(true);
  });

  it("forgets a pull whose view was left before it ended", async () => {
    const p = pulls();
    await p.run(KEY, succeed, () => "1:northwind/ledger:8");
    expect(p.status(KEY)).toBeNull();
  });
});

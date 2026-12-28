import { describe, expect, it } from "bun:test";
import { task } from "./overviewFixtures";
import { belongsTo, costLabel } from "./overviewModel";
import { RunHistory } from "./runHistory";

describe("RunHistory", () => {
  it("keeps a finished run after the service drops it, newest first", () => {
    const history = new RunHistory();
    history.collect([task({ id: "a", status: "done", finished_at_ms: 1 }), task({ id: "b", status: "failed", finished_at_ms: 2 })]);
    expect(history.collect([task({ id: "c" })]).map((run) => run.id)).toEqual(["c", "b", "a"]);
  });

  it("drops the finished row when the same task runs again", () => {
    const history = new RunHistory();
    history.collect([task({ id: "a", status: "done", finished_at_ms: 1 })]);
    expect(history.collect([task({ id: "a" })]).map((run) => run.status)).toEqual(["running"]);
    expect(history.collect([])).toEqual([]);
  });

  it("places a run by its remote, or by root when it names none", () => {
    const repo = { remote: "northwind/ledger", root: "/work/northwind/ledger" };
    expect(belongsTo(task({ id: "a", remote_repo: "Northwind/Ledger", repo_root: "/elsewhere" }), repo)).toBe(true);
    expect(belongsTo(task({ id: "a", remote_repo: "northwind/other" }), repo)).toBe(false);
    expect(belongsTo(task({ id: "a", remote_repo: null }), repo)).toBe(true);
    expect(belongsTo(task({ id: "a", remote_repo: null, repo_root: "" }), { ...repo, root: "" })).toBe(false);
  });

  it("labels an estimate as one", () => {
    expect([costLabel(null), costLabel(0.004), costLabel(1.5)]).toEqual(["—", "est. <$0.01", "est. $1.50"]);
  });
});

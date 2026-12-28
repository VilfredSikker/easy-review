import { describe, expect, it } from "bun:test";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { RepoSetup } from "$lib/protocol/generated/RepoSetup";
import { OverviewData, type OverviewSource } from "./overviewData";
import { EVERYTHING_WAITING, LEDGER_PROJECT, ROOT, WAITING_FROM_VOTES } from "./overviewFixtures";
import { RunHistory } from "./runHistory";

function backend(values: Record<string, Resource>, read: ResourceKey[] = []) {
  return {
    resources: {
      read(key: ResourceKey) {
        read.push(key);
        const value = values[key.kind];
        return value ? { key, version: 1, value } : undefined;
      },
    },
  };
}

function source(over: Partial<OverviewSource> = {}): OverviewSource {
  return { project: LEDGER_PROJECT, root: ROOT, setup: null, runs: new RunHistory(), ...over };
}

const NOW = Date.parse("2026-12-25T12:00:00Z");

describe("OverviewData", () => {
  it("reads only its own keys", () => {
    const read: ResourceKey[] = [];
    void new OverviewData(backend({}, read), source(), () => NOW).view;
    expect(read.map((key) => key.kind).sort()).toEqual([
      "activity", "analytics", "jobs", "knowledge", "memory", "prs", "repo_findings",
    ]);
    expect(read.find((key) => key.kind === "analytics")).toEqual({ kind: "analytics", remote: "northwind/ledger", window_days: 30 });
    expect(read.find((key) => key.kind === "knowledge")).toEqual({ kind: "knowledge", remote: "northwind/ledger", root: ROOT });
  });

  it("holds every card back until its value arrives", () => {
    const view = new OverviewData(backend({}), source(), () => NOW).view;
    expect([view?.knowledge, view?.memory, view?.analytics, view?.changes, view?.runs, view?.findings, view?.prs]).toEqual(
      Array(7).fill(null),
    );
  });

  it("reads nothing for a project with no remote", () => {
    const read: ResourceKey[] = [];
    const data = new OverviewData(backend({}, read), source({ project: { ...LEDGER_PROJECT, remote: null } }), () => NOW);
    expect(data.view).toBeNull();
    expect(read).toEqual([]);
  });

  const everything = () => new OverviewData(backend(EVERYTHING_WAITING), source(), () => NOW).view;

  it("lists the worst knowledge first and the proposals with where they came from", () => {
    const view = everything();
    expect(view?.knowledge?.rows.map((row) => [row.title, row.label, row.refreshable])).toEqual([
      ["Storage layer", "Out of date", true],
      ["Payments flow", "Aging", true],
      ["Review rules", "Current", false],
    ]);
    expect(view?.knowledge?.rows[1].detail).toBe("18% of routed lines changed, 2 new files");
    expect(view?.knowledge?.pending).toBe(1);
    expect(view?.memory?.waiting.map((entry) => [entry.provenance, entry.fromContributor])).toEqual([
      ["From 3 dismissed findings on PR #412, #418, #421 · deep review on PR #421", false],
      ["Default review on PR #409", true],
    ]);
    expect(view?.memory?.footer).toBe("38 entries kept · used in 22 of 30 recorded reviews in the last 30 days");
  });

  it("counts the entries waiting from GitHub votes", () => {
    expect(everything()?.memory?.fromVotes).toBeNull();
    const view = new OverviewData(backend(WAITING_FROM_VOTES), source(), () => NOW).view;
    expect(view?.memory?.fromVotes).toBe("2 waiting from GitHub votes");
    expect(view?.memory?.waiting[0].provenance).toBe("From GitHub votes at setup · voted down 3 of 3 times on PRs #409, #412");
  });

  it("summarises the last 30 days and what agents changed", () => {
    const view = everything();
    expect(view?.analytics?.flows[0]).toEqual({ flow: "Default", reviews: 41, kept: "62%", timeToDecide: "6m" });
    expect(view?.analytics?.mostDismissed).toEqual({ category: "style nits in tests", dismissed: 23 });
    expect(view?.changes?.map((line) => [line.text, line.result])).toEqual([
      ["Deep review on PR #421 confirmed a knowledge doc: Review rules", "Applied"],
      ["Deep review on PR #421 proposed a memory entry", "Waiting for you"],
      ["Default review on PR #419 flagged a knowledge doc: Storage layer", "Marked out of date"],
    ]);
  });

  it("lists this repo's runs, undecided findings and pull requests", () => {
    const view = everything();
    expect(view?.runs?.map((run) => [run.state, run.cost])).toEqual([["Running", "est. $0.42"], ["Finished", "—"]]);
    expect(view?.findings?.rows.map((row) => row.source)).toEqual(["PR #421", "feature/postings"]);
    expect(view?.prs?.toReview.map((pr) => pr.number)).toEqual([421]);
    expect(view?.prs?.mine.map((pr) => pr.meta)).toEqual(["draft"]);
  });

  it("says when setup never ran", () => {
    const setup = { status: "never_set_up" } as RepoSetup;
    expect(new OverviewData(backend({}), source({ setup }), () => NOW).view?.neverSetUp).toBe(true);
  });
});

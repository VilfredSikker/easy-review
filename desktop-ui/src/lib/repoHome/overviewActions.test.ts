import { describe, expect, it } from "bun:test";
import type { Command } from "$lib/protocol/generated/Command";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { AppRoute } from "$lib/nav/routes";
import { OverviewActions } from "./overviewActions";
import { LEDGER_PROJECT, ROOT } from "./overviewFixtures";

function setup(options: { tab?: { pr_number: number | null; branch: string }; fail?: boolean; project?: typeof LEDGER_PROJECT } = {}) {
  const sent: Command[] = [];
  const gone: AppRoute[] = [];
  const tabs = { kind: "tabs", active: 7, tabs: [{ key: 7, ...(options.tab ?? { pr_number: 421, branch: "x" }) }] } as unknown as Resource;
  const actions = new OverviewActions({
    resources: {
      send: (command) => {
        sent.push(command);
        return options.fail ? Promise.reject(new Error("refused")) : Promise.resolve({ changed: [], created: null });
      },
      whenAt: () => Promise.resolve(),
      get: (key) => (key.kind === "tabs" ? { key, version: 1, value: tabs } : undefined),
    },
    project: () => options.project ?? LEDGER_PROJECT,
    go: (route) => gone.push(route),
  });
  return { actions, sent, gone };
}

describe("OverviewActions", () => {
  it("sends a memory decision for the project's remote", async () => {
    const { actions, sent } = setup();
    await actions.decide({ kind: "keep", id: "m1" });
    expect(sent).toEqual([{ kind: "memory_proposal", remote: "northwind/ledger", action: { kind: "keep", id: "m1" } }]);
  });

  it("refreshes one doc from the project's root", async () => {
    const { actions, sent } = setup();
    await actions.refresh("d1");
    expect(sent).toEqual([{ kind: "refresh_knowledge", remote: "northwind/ledger", root: ROOT, docIds: ["d1"] }]);
  });

  it("opens a finding's PR at its file", async () => {
    const { actions, sent, gone } = setup();
    await actions.openFinding({ findingId: "f", pr: 421, branch: null, title: "t", severity: "high", file: "a.rs", line: 1 });
    expect(sent).toEqual([{ kind: "open_pr_review", projectId: "ledger", prNumber: 421, replace: false }]);
    expect(gone).toEqual([{ to: "diff", tab: 7, file: "a.rs" }]);
  });

  it("opens a PR by owner and repo when the project has no clone", async () => {
    const { actions, sent, gone } = setup({ project: { ...LEDGER_PROJECT, remoteOnly: true } });
    await actions.openPr(421);
    expect(sent).toEqual([{ kind: "open_remote_pr", owner: "northwind", repo: "ledger", number: 421, replace: false }]);
    expect(gone).toEqual([{ to: "overview", tab: 7 }]);
  });

  it("stays put when the tab that answered is not the one asked for", async () => {
    const { actions, gone } = setup({ tab: { pr_number: 9, branch: "x" } });
    await actions.openPr(421);
    expect(gone).toEqual([]);
  });

  it("passes a refusal on", async () => {
    const { actions, gone } = setup({ fail: true });
    await expect(actions.openPr(421)).rejects.toThrow("refused");
    expect(gone).toEqual([]);
  });
});

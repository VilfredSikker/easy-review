import { describe, expect, it } from "bun:test";
import { resourceClient, type Invoke } from "$lib/protocol/client";
import type { Command } from "$lib/protocol/generated/Command";
import { repoSetupKey } from "$lib/repoSetup";
import { setup } from "$lib/repoSetupFixture";
import { ResourceStore } from "./resourceStore";
import { RepoSetupAdapter } from "./repoSetupAdapter";

const settle = () => new Promise((r) => setTimeout(r, 0));

function adapter(fail: string | null = null) {
  const sent: Command[] = [];
  const reported: string[] = [];
  let version = 1;
  const run: Invoke = async <T,>(command: string, args: Record<string, unknown>): Promise<T> => {
    if (command === "er_send") {
      const wire = args.command as Command;
      sent.push(wire);
      if (fail && wire.kind === fail) throw Object.assign(new Error("still checking"), { kind: "refused" });
      version += 1;
      const root = (wire as { root: string }).root;
      return { changed: [{ key: { kind: "repo_setup", root }, version }], created: null } as T;
    }
    const keys = args.keys as { kind: string; root: string }[];
    return keys.map((key) => ({ key, version, value: { kind: "repo_setup", ...setup({ root: key.root }) } })) as T;
  };
  const store = new ResourceStore(resourceClient(run, async () => () => {}), 60_000);
  let active = "/a";
  const setups = new RepoSetupAdapter({ store, root: () => active, report: (m) => reported.push(m) });
  const activate = (root: string | null) => {
    active = root ?? "";
    if (root) store.show(repoSetupKey(root));
    setups.check();
  };
  return { activate, reported, sent, setups, store };
}

describe("RepoSetupAdapter", () => {
  it("checks a repo once when it is first opened and shows its setup", async () => {
    const { activate, sent, setups } = adapter();
    activate("/a");
    await settle();
    activate("/b");
    activate("/a");
    await settle();
    expect(sent).toEqual([
      { kind: "check_repo_setup", root: "/a", fresh: false },
      { kind: "check_repo_setup", root: "/b", fresh: false },
    ]);
    expect(setups.setup?.root).toBe("/a");
    expect(setups.setup?.offer).toBe(true);
  });

  it("starts, dismisses and accepts only through service commands on the active root", async () => {
    const { activate, sent, setups } = adapter();
    activate("/a");
    await settle();
    expect(await setups.start()).toBe(true);
    expect(await setups.dismiss()).toBe(true);
    expect(await setups.accept()).toBe(true);
    expect(await setups.recheck()).toBe(true);
    expect(sent.slice(1)).toEqual([
      { kind: "start_repo_setup", root: "/a", commit: "0123456789ab" },
      { kind: "dismiss_repo_setup", root: "/a" },
      { kind: "accept_repo_setup", root: "/a" },
      { kind: "check_repo_setup", root: "/a", fresh: true },
    ]);
  });

  it("sends nothing with no repo open and reports a refused start", async () => {
    const empty = adapter();
    empty.activate(null);
    expect(await empty.setups.start()).toBe(false);
    expect(empty.sent).toEqual([]);
    expect(empty.setups.setup).toBeNull();

    const refused = adapter("start_repo_setup");
    refused.activate("/a");
    await settle();
    expect(await refused.setups.start()).toBe(false);
    expect(refused.reported).toEqual(["Repo setup: still checking"]);
  });

  it("is keyed by the root it is given, with no tab open", async () => {
    const sent: Command[] = [];
    const root = "/work/northwind/ledger";
    const run: Invoke = async <T,>(command: string, args: Record<string, unknown>): Promise<T> => {
      if (command === "er_send") {
        sent.push(args.command as Command);
        return { changed: [], created: null } as T;
      }
      const keys = args.keys as { kind: string; root: string }[];
      return keys.map((key) => ({ key, version: 1, value: { kind: "repo_setup", ...setup({ root: key.root }) } })) as T;
    };
    const store = new ResourceStore(resourceClient(run, async () => () => {}), 60_000);
    const setups = new RepoSetupAdapter({ store, root: () => root, report: () => {} });
    store.show(repoSetupKey(root));
    await settle();

    expect(setups.setup?.root).toBe(root);
    expect(await setups.setSettings("northwind/ledger", { staleThresholdPct: 40 })).toBe(true);
    expect(await setups.start()).toBe(true);
    expect(await setups.readFeedback()).toBe(true);
    expect(sent).toEqual([
      {
        kind: "set_repo_setup_settings",
        remote: "northwind/ledger",
        settings: {
          staleThresholdPct: 40,
          suggestOnInstructionFiles: null,
          suggestOnOutOfDateDocs: null,
          suggestOnFlaggedDocs: null,
          githubFeedbackAgentPass: null,
        },
      },
      { kind: "start_repo_setup", root, commit: "0123456789ab" },
      { kind: "read_github_feedback", root },
    ]);
  });
});

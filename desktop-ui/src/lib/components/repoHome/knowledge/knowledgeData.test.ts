import { describe, expect, it } from "bun:test";
import type { Ack } from "$lib/protocol/generated/Ack";
import type { Command } from "$lib/protocol/generated/Command";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { knowledge } from "./knowledgeFixture";
import { KnowledgeData, knowledgeKey, type KnowledgeTarget } from "./knowledgeData";

const LEDGER: KnowledgeTarget = { remote: "northwind/ledger", root: "/work/northwind/ledger" };

function held(fail: string | null = null) {
  const read: ResourceKey[] = [];
  const sent: Command[] = [];
  const awaited: { key: ResourceKey; version: number }[] = [];
  const values = new Map<string, Versioned<Resource>>();
  let target: KnowledgeTarget | null = LEDGER;
  const resources = {
    read: (key: ResourceKey) => {
      read.push(key);
      return values.get(JSON.stringify(key));
    },
    send: async (command: Command): Promise<Ack> => {
      sent.push(command);
      if (fail) throw Object.assign(new Error(fail), { kind: "refused" });
      return { changed: [{ key: knowledgeKey(LEDGER.remote, LEDGER.root), version: 2 }], created: null };
    },
    whenAt: async (key: ResourceKey, version: number) => {
      awaited.push({ key, version });
    },
  };
  const data = new KnowledgeData({ resources }, () => target);
  return {
    data,
    read,
    sent,
    awaited,
    point: (next: KnowledgeTarget | null) => (target = next),
    put: () =>
      values.set(JSON.stringify(knowledgeKey(LEDGER.remote, LEDGER.root)), {
        key: knowledgeKey(LEDGER.remote, LEDGER.root),
        version: 1,
        value: { kind: "knowledge", ...knowledge() },
      }),
  };
}

describe("KnowledgeData", () => {
  it("reads the project's key only, and nothing with no project", () => {
    const { data, read, point, put } = held();
    put();
    expect(data.knowledge?.docs).toHaveLength(3);
    point(null);
    expect(data.knowledge).toBeNull();
    expect(read).toEqual([knowledgeKey(LEDGER.remote, LEDGER.root)]);
  });

  it("sends edits and refreshes for the repo and waits for what they wrote", async () => {
    const { data, sent, awaited } = held();
    expect(await data.edit({ kind: "mark_checked", id: "payments" })).toBeNull();
    expect(await data.refresh(["payments"])).toBeNull();
    expect(sent).toEqual([
      { kind: "knowledge_edit", remote: LEDGER.remote, edit: { kind: "mark_checked", id: "payments" } },
      { kind: "refresh_knowledge", remote: LEDGER.remote, root: LEDGER.root, docIds: ["payments"] },
    ]);
    expect(awaited[0]).toEqual({ key: knowledgeKey(LEDGER.remote, LEDGER.root), version: 2 });
  });

  it("returns why a command was refused, and sends nothing with no project", async () => {
    const { data, sent, point } = held("The knowledge file can't be read");
    expect(await data.edit({ kind: "delete", id: "payments" })).toBe("The knowledge file can't be read");
    point(null);
    expect(await data.edit({ kind: "delete", id: "payments" })).toBe("No project is open");
    expect(sent).toHaveLength(1);
  });
});

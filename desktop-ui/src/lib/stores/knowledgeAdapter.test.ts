import { describe, expect, it } from "bun:test";
import type { Ack } from "$lib/protocol/generated/Ack";
import type { Command } from "$lib/protocol/generated/Command";
import type { Knowledge } from "$lib/protocol/generated/Knowledge";
import type { Resource } from "$lib/protocol/generated/Resource";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import type { Versioned } from "$lib/protocol/generated/Versioned";
import { KnowledgeAdapter, knowledgeKey, type KnowledgeProject } from "./knowledgeAdapter";

const LEDGER: KnowledgeProject = { remote: "northwind/ledger", root_path: "/src/ledger", remote_only: false };

function knowledge(o: Partial<Knowledge> = {}): Knowledge {
  return { repo: "northwind/ledger", docs: [], pending: [], staleThresholdPct: 30, head: null, damaged: false, ...o };
}

function fakeStore(fail: string | null = null) {
  const shown: string[] = [];
  const released: string[] = [];
  const sent: Command[] = [];
  const awaited: { key: ResourceKey; version: number }[] = [];
  const values = new Map<string, Versioned<Resource>>();
  let version = 1;
  const store = {
    get: (key: ResourceKey) => values.get(JSON.stringify(key)),
    show: (key: ResourceKey) => {
      shown.push(JSON.stringify(key));
      return () => released.push(JSON.stringify(key));
    },
    send: async (command: Command): Promise<Ack> => {
      sent.push(command);
      if (fail) throw Object.assign(new Error(fail), { kind: "refused" });
      version += 1;
      const key = knowledgeKey("northwind/ledger", "/src/ledger");
      return { changed: [{ key, version }], created: null };
    },
    whenAt: async (key: ResourceKey, at: number) => {
      awaited.push({ key, version: at });
    },
  };
  const put = (key: ResourceKey, value: Resource) => values.set(JSON.stringify(key), { key, version, value });
  return { store, shown, released, sent, awaited, put };
}

function adapter(fail: string | null = null) {
  const fake = fakeStore(fail);
  const reported: string[] = [];
  let project: KnowledgeProject | null = LEDGER;
  const knowledgeOf = new KnowledgeAdapter({
    store: fake.store as never,
    project: () => project,
    report: (message) => reported.push(message),
  });
  const open = (next: KnowledgeProject | null) => {
    project = next;
    knowledgeOf.follow();
  };
  return { ...fake, reported, adapter: knowledgeOf, open };
}

describe("KnowledgeAdapter", () => {
  it("shows the open project's knowledge once and releases it when the project changes", () => {
    const { adapter: held, open, shown, released } = adapter();
    open(LEDGER);
    open(LEDGER);
    open({ remote: "northwind/payroll", root_path: "/src/payroll", remote_only: false });
    open(null);
    expect(shown).toEqual([
      JSON.stringify(knowledgeKey("northwind/ledger", "/src/ledger")),
      JSON.stringify(knowledgeKey("northwind/payroll", "/src/payroll")),
    ]);
    expect(released).toEqual(shown);
    expect(held.knowledge).toBeNull();
  });

  it("holds nothing for a project with no remote, and no root for a remote-only one", () => {
    const { open, shown } = adapter();
    open({ remote: null, root_path: "/src/scratch", remote_only: false });
    expect(shown).toEqual([]);
    open({ remote: "northwind/ledger", root_path: "", remote_only: true });
    expect(shown).toEqual([JSON.stringify(knowledgeKey("northwind/ledger", ""))]);
  });

  it("reads the held value for the open project only", () => {
    const { adapter: held, open, put } = adapter();
    open(LEDGER);
    put(knowledgeKey("northwind/ledger", "/src/ledger"), { kind: "knowledge", ...knowledge({ head: "4f2c9a1" }) });
    expect(held.knowledge?.head).toBe("4f2c9a1");
    open({ remote: "northwind/payroll", root_path: "/src/payroll", remote_only: false });
    expect(held.knowledge).toBeNull();
  });

  it("sends an edit for the open repo and waits until the store holds what it wrote", async () => {
    const { adapter: held, open, sent, awaited } = adapter();
    open(LEDGER);
    expect(await held.edit({ kind: "mark_checked", id: "storage-layer" })).toBe(true);
    expect(sent).toEqual([{ kind: "knowledge_edit", remote: "northwind/ledger", edit: { kind: "mark_checked", id: "storage-layer" } }]);
    expect(awaited).toEqual([{ key: knowledgeKey("northwind/ledger", "/src/ledger"), version: 2 }]);
  });

  it("reports a refused edit and sends nothing with no project open", async () => {
    const { adapter: held, open, reported, sent } = adapter("The knowledge file can't be read");
    open(LEDGER);
    expect(await held.edit({ kind: "delete", id: "storage-layer" })).toBe(false);
    expect(reported).toEqual(["Knowledge: The knowledge file can't be read"]);
    open(null);
    expect(await held.edit({ kind: "delete", id: "storage-layer" })).toBe(false);
    expect(sent).toHaveLength(1);
  });
});

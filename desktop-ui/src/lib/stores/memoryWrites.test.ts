import { describe, expect, it } from "bun:test";
import type { Command } from "$lib/protocol/generated/Command";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import { memoryEdit, memoryKey, memoryProposalAction, memoryWrites } from "./memoryWrites";

function harness() {
  const sent: Command[] = [];
  const waited: [ResourceKey, number][] = [];
  const { route } = memoryWrites({
    send: async (command) => {
      sent.push(command);
      return { changed: [{ key: memoryKey("acme/widgets"), version: 4 }], created: null };
    },
    whenAt: async (key, version) => {
      waited.push([key, version]);
    },
  });
  return { sent, waited, route };
}

describe("memoryWrites", () => {
  it("sends an edit for the repository and waits for the version it moved", async () => {
    const { sent, waited, route } = harness();
    await route("edit_memory", { remote: "acme/widgets", edit: { kind: "set_enabled", id: "m-1", enabled: true } });
    expect(sent).toEqual([
      { kind: "edit_memory", remote: "acme/widgets", edit: { kind: "set_enabled", id: "m-1", enabled: true } },
    ]);
    expect(waited).toEqual([[{ kind: "memory", remote: "acme/widgets" }, 4]]);
  });

  it("sends a proposal decision and a condense for the repository", async () => {
    const { sent, waited, route } = harness();
    await route("memory_proposal", { remote: " northwind/ledger ", action: { kind: "reject", id: "agent-1" } });
    await route("run_memory_condense_for", { remote: "northwind/ledger" });
    expect(sent).toEqual([
      { kind: "memory_proposal", remote: "northwind/ledger", action: { kind: "reject", id: "agent-1" } },
      { kind: "run_memory_condense_for", remote: "northwind/ledger" },
    ]);
    expect(waited).toHaveLength(2);
  });

  it("refuses a proposal decision or a condense it cannot read", async () => {
    const { sent, route } = harness();
    await expect(route("memory_proposal", { remote: "northwind/ledger", action: { kind: "keep" } })).rejects.toThrow();
    await expect(route("memory_proposal", { action: { kind: "keep_all_own" } })).rejects.toThrow();
    await expect(route("run_memory_condense_for", { remote: " " })).rejects.toThrow();
    expect(sent).toEqual([]);
  });

  it("leaves other commands to other routes and refuses an edit it cannot read", async () => {
    const { sent, route } = harness();
    expect(route("dismiss_finding", {})).toBeNull();
    await expect(route("edit_memory", { remote: "acme/widgets", edit: { kind: "add", text: " " } })).rejects.toThrow();
    await expect(route("edit_memory", { edit: { kind: "delete", id: "m-1" } })).rejects.toThrow();
    expect(sent).toEqual([]);
  });
});

describe("memoryEdit", () => {
  it("accepts each edit with its fields and trims the text", () => {
    expect(memoryEdit({ kind: "add", text: "  keep  " })).toEqual({ kind: "add", text: "keep" });
    expect(memoryEdit({ kind: "edit", id: "m-1", text: "x" })).toEqual({ kind: "edit", id: "m-1", text: "x" });
    expect(memoryEdit({ kind: "set_enabled", id: "m-1", enabled: false })).toEqual({
      kind: "set_enabled",
      id: "m-1",
      enabled: false,
    });
    expect(memoryEdit({ kind: "delete", id: "m-1" })).toEqual({ kind: "delete", id: "m-1" });
  });

  it("refuses an edit with missing or empty fields", () => {
    expect(memoryEdit({ kind: "add", text: "   " })).toBeNull();
    expect(memoryEdit({ kind: "edit", text: "x" })).toBeNull();
    expect(memoryEdit({ kind: "set_enabled", id: "m-1" })).toBeNull();
    expect(memoryEdit({ kind: "forget" })).toBeNull();
    expect(memoryEdit(null)).toBeNull();
  });
});

describe("memoryProposalAction", () => {
  it("accepts each decision with its fields and trims the kept text", () => {
    expect(memoryProposalAction({ kind: "keep", id: "agent-1" })).toEqual({ kind: "keep", id: "agent-1" });
    expect(memoryProposalAction({ kind: "keep_edited", id: "agent-1", text: " x " })).toEqual({
      kind: "keep_edited",
      id: "agent-1",
      text: "x",
    });
    expect(memoryProposalAction({ kind: "reject", id: "agent-1" })).toEqual({ kind: "reject", id: "agent-1" });
    expect(memoryProposalAction({ kind: "keep_all_own" })).toEqual({ kind: "keep_all_own" });
  });

  it("refuses a decision with missing or empty fields", () => {
    expect(memoryProposalAction({ kind: "keep", id: "" })).toBeNull();
    expect(memoryProposalAction({ kind: "keep_edited", id: "agent-1", text: "  " })).toBeNull();
    expect(memoryProposalAction({ kind: "reject" })).toBeNull();
    expect(memoryProposalAction({ kind: "approve", id: "agent-1" })).toBeNull();
    expect(memoryProposalAction(null)).toBeNull();
  });
});

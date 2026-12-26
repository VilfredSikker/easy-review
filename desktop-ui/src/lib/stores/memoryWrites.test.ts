import { describe, expect, it } from "bun:test";
import type { Command } from "$lib/protocol/generated/Command";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import { memoryEdit, memoryKey, memoryWrites } from "./memoryWrites";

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

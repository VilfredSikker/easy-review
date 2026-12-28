import { describe, expect, it } from "bun:test";
import type { ResourceKey } from "$lib/protocol/generated/ResourceKey";
import { KeyHolds } from "./keyHolds";

function holds() {
  const shown: string[] = [];
  const released: string[] = [];
  const keys = new KeyHolds((key: ResourceKey) => {
    const name = JSON.stringify(key);
    shown.push(name);
    return () => released.push(name);
  });
  return { keys, shown, released };
}

const diff = (tab: number): ResourceKey => ({ kind: "diff", tab });
const prs = (remote: string): ResourceKey => ({ kind: "prs", remote });

describe("KeyHolds", () => {
  it("keeps the keys of tabs still open when the strip moves", () => {
    const { keys, shown, released } = holds();
    keys.hold([diff(1), prs("a/b"), diff(2), prs("a/b")]);
    expect(shown).toHaveLength(3);
    const change = keys.hold([diff(1), prs("a/b"), diff(3)]);
    expect(change).toEqual({ kept: 2, shown: 1, released: 1 });
    expect(released).toEqual([JSON.stringify(diff(2))]);
    expect(shown).toHaveLength(4);
  });

  it("does nothing when the strip names the same keys", () => {
    const { keys, shown, released } = holds();
    keys.hold([diff(1)]);
    expect(keys.hold([{ tab: 1, kind: "diff" } as ResourceKey])).toEqual({ kept: 1, shown: 0, released: 0 });
    expect(shown).toHaveLength(1);
    expect(released).toHaveLength(0);
  });

  it("releases every key on teardown", () => {
    const { keys, released } = holds();
    keys.hold([diff(1), diff(2)]);
    keys.releaseAll();
    expect(released).toHaveLength(2);
  });
});

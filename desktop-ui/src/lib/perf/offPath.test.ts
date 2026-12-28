import { afterEach, describe, expect, it } from "bun:test";
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";
import { profileStart } from "./span";
import { restoreProfileSwitch, useProfileSwitch } from "./testSupport";

afterEach(restoreProfileSwitch);

function sources(dir: string, out: string[] = []): string[] {
  for (const name of readdirSync(dir)) {
    const path = join(dir, name);
    if (statSync(path).isDirectory()) sources(path, out);
    else if (/\.(ts|svelte)$/.test(name) && !name.endsWith(".test.ts")) out.push(path);
  }
  return out;
}

describe("span off path", () => {
  it("returns null so a call site never builds its fields", () => {
    useProfileSwitch(null);
    const end = profileStart("off");
    expect(end).toBeNull();
    const boom = () => {
      throw new Error("fields evaluated while off");
    };
    expect(() => end?.({ x: boom() })).not.toThrow();
  });

  it("every call site ends its span with optional call", () => {
    const root = join(import.meta.dir, "..");
    for (const file of sources(root)) {
      const text = readFileSync(file, "utf8");
      if (!/= profileStart\(/.test(text)) continue;
      expect(text.match(/(?<![\w.?])end\(/g) ?? []).toEqual([]);
    }
  });
});
